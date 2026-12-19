use std::{io::Cursor, sync::Mutex, time::Duration};
use tokio::sync::{mpsc, oneshot, watch};

#[derive(Default)]
pub struct Playback {
    current: Mutex<Option<watch::Sender<bool>>>,
    device: tokio::sync::Mutex<()>,
}

pub struct Session<'a> {
    playback: &'a Playback,
    cancellation: watch::Receiver<bool>,
    _device: tokio::sync::MutexGuard<'a, ()>,
}

impl Playback {
    pub async fn begin(&self) -> Option<Session<'_>> {
        let (sender, mut cancellation) = watch::channel(false);
        if let Some(previous) = self.current.lock().unwrap().replace(sender) {
            previous.send_replace(true);
        }
        let device = tokio::select! {
            biased;
            _ = cancellation.wait_for(|cancelled| *cancelled) => return None,
            device = self.device.lock() => device,
        };
        if *cancellation.borrow() {
            return None;
        }
        Some(Session {
            playback: self,
            cancellation,
            _device: device,
        })
    }

    pub fn stop(&self) -> bool {
        let Some(current) = self.current.lock().unwrap().take() else {
            return false;
        };
        current.send_replace(true);
        true
    }
}

impl Session<'_> {
    pub fn cancellation(&self) -> watch::Receiver<bool> {
        self.cancellation.clone()
    }

    pub fn cancelled(&self) -> bool {
        *self.cancellation.borrow()
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let mut current = self.playback.current.lock().unwrap();
        if current
            .as_ref()
            .is_some_and(|sender| sender.subscribe().same_channel(&self.cancellation))
        {
            current.take();
        }
    }
}

pub fn play_audio(
    mut audio: mpsc::Receiver<Vec<u8>>,
    ready: oneshot::Sender<()>,
    cancellation: watch::Receiver<bool>,
) -> Result<(), &'static str> {
    let (_stream, handle) =
        rodio::OutputStream::try_default().map_err(|_| "speech_device_unavailable")?;
    let sink = rodio::Sink::try_new(&handle).map_err(|_| "speech_device_unavailable")?;
    if ready.send(()).is_err() {
        return Ok(());
    }

    while let Some(wav) = audio.blocking_recv() {
        if *cancellation.borrow() {
            break;
        }
        let decoded =
            rodio::Decoder::new(Cursor::new(wav)).map_err(|_| "speech_invalid_playback_audio")?;
        sink.append(decoded);
        while !sink.empty() && !*cancellation.borrow() {
            std::thread::sleep(Duration::from_millis(25));
        }
        if *cancellation.borrow() {
            break;
        }
    }
    sink.stop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn replacement_cancels_the_old_reading_and_waits_for_the_device() {
        let playback = Playback::default();
        let first = playback.begin().await.unwrap();
        let mut replacement = std::pin::pin!(playback.begin());

        assert!(futures_util::poll!(&mut replacement).is_pending());
        assert!(first.cancelled());
        assert!(futures_util::poll!(&mut replacement).is_pending());

        drop(first);
        let second = replacement.await.unwrap();
        assert!(!second.cancelled());
        assert!(playback.stop());
        assert!(second.cancelled());
    }

    #[tokio::test]
    async fn stopping_also_cancels_a_reading_waiting_to_start() {
        let playback = Playback::default();
        let playing = playback.begin().await.unwrap();
        let mut waiting = std::pin::pin!(playback.begin());
        assert!(futures_util::poll!(&mut waiting).is_pending());

        assert!(playback.stop());
        assert!(waiting.await.is_none());
        assert!(playing.cancelled());
        assert!(!playback.stop());

        drop(playing);
        let next = playback.begin().await.unwrap();
        assert!(!next.cancelled());
    }
}
