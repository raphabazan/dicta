//! Local access by history id only. Session paths never come from the webview.
use super::{
    retention::{ordinary, LIMIT},
    Database, TranscriptionEntry,
};
use rusqlite::OptionalExtension;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const UNAVAILABLE: &str =
    "O áudio original não está mais disponível. O texto continua no histórico.";

fn original(root: &Path, id: &str) -> Option<PathBuf> {
    if !crate::dictation::valid_id(id) {
        return None;
    }
    let folder = root.join(id);
    for dir in [root, folder.as_path()] {
        let meta = fs::symlink_metadata(dir).ok()?;
        if !ordinary(&meta) || !meta.is_dir() {
            return None;
        }
    }
    let path = folder.join("audio.pcm");
    let meta = fs::symlink_metadata(&path).ok()?;
    (ordinary(&meta)
        && meta.is_file()
        && meta.len() > 0
        && meta.len() <= LIMIT
        && meta.len() % 2 == 0)
        .then_some(path)
}

// Never concatenate segment copies: those can overlap and may omit the final pause.
fn write_wav(mut out: impl Write, file: fs::File, rate: u32) -> io::Result<()> {
    let len = file.metadata()?.len();
    if rate == 0 || rate > 768000 || len == 0 || len > LIMIT || len % 2 != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = len as u32;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 2).to_le_bytes())?;
    out.write_all(b"\x02\0\x10\0data")?;
    out.write_all(&bytes.to_le_bytes())?;
    if io::copy(&mut file.take(len), &mut out)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    out.flush()
}

impl Database {
    pub fn mark_available_audio(
        &self,
        root: &Path,
        entries: &mut [TranscriptionEntry],
    ) -> rusqlite::Result<()> {
        // Resolve ids under the lock, then release SQLite before any filesystem checks.
        let sources = {
            let conn = self.conn.lock().unwrap();
            let mut query = conn.prepare(
                "SELECT s.id FROM transcriptions t JOIN dictation_sessions s ON t.source_id=s.id
                WHERE t.id=?1 AND s.status IN ('ready','recoverable','incomplete')",
            )?;
            entries
                .iter()
                .map(|entry| {
                    query
                        .query_row([entry.id], |row| row.get::<_, String>(0))
                        .optional()
                })
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (entry, source) in entries.iter_mut().zip(sources) {
            entry.has_audio = source.is_some_and(|id| original(root, &id).is_some());
        }
        Ok(())
    }

    fn open_original(&self, root: &Path, entry_id: i64) -> Result<(fs::File, u32), String> {
        let (id,rate)=self.conn.lock().unwrap().query_row(
            "SELECT s.id,json_extract(s.config,'$.rate') FROM transcriptions t JOIN dictation_sessions s ON t.source_id=s.id
                WHERE t.id=?1 AND s.status IN ('ready','recoverable','incomplete')",
            [entry_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u32>(1)?))
        ).map_err(|_|UNAVAILABLE)?;
        let path = original(root, &id).ok_or(UNAVAILABLE)?;
        Ok((fs::File::open(path).map_err(|_| UNAVAILABLE)?, rate))
    }

    pub fn history_wav(&self, root: &Path, entry_id: i64) -> Result<Vec<u8>, String> {
        let (file, rate) = self.open_original(root, entry_id)?;
        let mut wav = Vec::with_capacity(
            file.metadata().map_err(|_| UNAVAILABLE)?.len().min(LIMIT) as usize + 44,
        );
        write_wav(&mut wav, file, rate).map_err(|_| UNAVAILABLE)?;
        Ok(wav)
    }

    pub fn export_wav(
        &self,
        root: &Path,
        entry_id: i64,
        downloads: &Path,
    ) -> Result<PathBuf, String> {
        let (file, rate) = self.open_original(root, entry_id)?;
        let path = downloads.join(format!("Dicta-{entry_id}-{}.wav", crate::now_ms()));
        let out = fs::File::create_new(&path)
            .map_err(|_| "Não foi possível criar o arquivo em Downloads.")?;
        if write_wav(out, file, rate).is_err() {
            let _ = fs::remove_file(&path);
            return Err("Não foi possível salvar o áudio completo.".into());
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_wav_preserves_samples_and_export_survives_eviction() {
        let db = Database::new(":memory:".into()).unwrap();
        let base = std::env::temp_dir().join(format!(
            "dicta-export-{}-{}",
            std::process::id(),
            crate::now_ms()
        ));
        fs::create_dir(&base).unwrap();
        let root = base.join("sessions");
        let dir = root.join("1-2");
        fs::create_dir_all(&dir).unwrap();
        let pcm = dir.join("audio.pcm");
        let samples = [0i16, 1423, -211, i16::MAX, i16::MIN, -1];
        fs::write(
            &pcm,
            samples
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        db.conn.lock().unwrap().execute(r#"INSERT INTO dictation_sessions(id,status,created_at,config) VALUES ('1-2','ready',1,'{"rate":48000}')"#,[]).unwrap();
        db.save_result_once("1-2", "done", None, "model", "transcription")
            .unwrap();
        let mut page = db.load_history_page(1, 0).unwrap();
        db.mark_available_audio(&root, &mut page).unwrap();
        assert!(page[0].has_audio);
        let id = page[0].id.unwrap();
        let wav = db.history_wav(&root, id).unwrap();
        let exported = db.export_wav(&root, id, &base).unwrap();
        fs::remove_file(&pcm).unwrap();
        db.mark_available_audio(&root, &mut page).unwrap();
        assert!(!page[0].has_audio);
        assert!(db.history_wav(&root, id).is_err());
        assert_eq!(fs::read(&exported).unwrap(), wav);
        let reader = hound::WavReader::new(io::Cursor::new(wav)).unwrap();
        assert_eq!(reader.spec().sample_rate, 48000);
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(
            reader
                .into_samples::<i16>()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            samples
        );
        assert!(original(&root, "../1-2").is_none());
        fs::remove_dir_all(base).unwrap();
    }
}
