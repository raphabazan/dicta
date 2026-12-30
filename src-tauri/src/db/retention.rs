//! Bounded storage for recent Dicta recordings. Never follow paths from segment rows.
use super::Database;
use rusqlite::OptionalExtension;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) const LIMIT: u64 = 200_000_000;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn enforce(db: &Database, profile: &Path) -> bool {
    match prune(db, profile, LIMIT) {
        Ok(0) => false,
        Ok(count) => {
            crate::diagnostics::event(
                "audio_retention",
                serde_json::json!({"expired":count,"limit":LIMIT}),
            );
            true
        }
        Err(_) => {
            crate::diagnostics::event("audio_retention_failed", serde_json::json!({"limit":LIMIT}));
            true // Refresh in case some items were already expired.
        }
    }
}

pub(super) fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        } // junction or other reparse point
    }
    !meta.file_type().is_symlink()
}

fn managed_audio(name: &str) -> bool {
    name == "audio.pcm"
        || name
            .strip_prefix("segment-")
            .and_then(|s| s.strip_suffix(".wav"))
            .is_some_and(|n| n.len() >= 4 && n.bytes().all(|b| b.is_ascii_digit()))
}

enum Source {
    Completed(String),
    Session(String),
    Legacy(i64),
}
struct Recording {
    at: i64,
    source: Source,
    files: Vec<PathBuf>,
    bytes: u64,
}

fn remove_audio(files: &[PathBuf]) -> io::Result<()> {
    for path in files {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn prune(db: &Database, profile: &Path, limit: u64) -> Result<usize> {
    let root = profile.join("sessions");
    let queue = profile.join("queue");
    if !ordinary(&fs::symlink_metadata(&root)?) || !ordinary(&fs::symlink_metadata(&queue)?) {
        return Err("unsafe recording root".into());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let id = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata()?;
        if !crate::dictation::valid_id(&id) || !ordinary(&meta) || !meta.is_dir() {
            continue;
        }
        let Some((status, created_at)) = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT status,created_at FROM dictation_sessions WHERE id=?1 AND claimed_until<?2",
                rusqlite::params![id, crate::now_ms()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        else {
            continue;
        };
        let mut files = Vec::new();
        let mut bytes = 0;
        for file in fs::read_dir(entry.path())? {
            let file = file?;
            if !managed_audio(&file.file_name().to_string_lossy()) {
                continue;
            }
            let meta = file.metadata()?;
            if ordinary(&meta) && meta.is_file() {
                // Successful sessions no longer need per-request copies. The PCM
                // is continuous and includes pauses, overlap boundaries and the tail.
                if status == "ready" && file.file_name() != "audio.pcm" {
                    fs::remove_file(file.path())?;
                    continue;
                }
                bytes += meta.len();
                files.push(file.path());
            }
        }
        if files.is_empty() {
            continue;
        }
        match status.as_str() {
            "ready" => items.push(Recording {
                at: created_at,
                source: Source::Completed(id),
                files,
                bytes,
            }),
            "expired" | "cancelled" => {
                // Finish an interrupted deletion even if the budget is now sufficient.
                remove_audio(&files)?;
                let _ = fs::remove_dir(entry.path());
            }
            "incomplete" | "recoverable" => items.push(Recording {
                at: created_at,
                source: Source::Session(id),
                files,
                bytes,
            }),
            _ => {}
        }
    }
    // The old queue predates session directories. Only direct children of queue/ qualify.
    for item in db.load_queue()? {
        let Some(path) = item.audio_path.map(PathBuf::from) else {
            continue;
        };
        if path.parent() != Some(queue.as_path())
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if ordinary(&meta) && meta.is_file() {
            items.push(Recording {
                at: item.created_at,
                source: Source::Legacy(item.id),
                files: vec![path],
                bytes: meta.len(),
            });
        }
    }
    items.sort_by_key(|item| item.at);
    let mut total: u64 = items.iter().map(|item| item.bytes).sum();
    let mut expired = 0;
    for item in items {
        if total <= limit {
            break;
        }
        match item.source {
            Source::Completed(id) => {
                // Evict the file only. History, delivery status and retry state stay intact.
                remove_audio(&item.files)?;
                let _ = fs::remove_dir(root.join(id));
            }
            Source::Session(id) => {
                let mut conn = db.conn.lock().unwrap();
                let tx = conn.transaction()?;
                if tx.execute("UPDATE dictation_sessions SET status='expired' WHERE id=?1 AND status IN ('recoverable','incomplete') AND claimed_until<?2",rusqlite::params![id,crate::now_ms()])? == 0 {
                    continue;
                }
                // Keep the preview at its original date, without changing the latest paste.
                tx.execute("INSERT OR IGNORE INTO transcriptions(source_id,text,timestamp,duration_ms,model,mode)
                    SELECT id,text,created_at,duration_ms,CASE WHEN json_valid(config) THEN json_extract(config,'$.asr_model') END,'partial'
                    FROM dictation_sessions WHERE id=?1 AND length(trim(text))>0",[&id])?;
                tx.commit()?;
                drop(conn);
                remove_audio(&item.files)?;
                let _ = fs::remove_dir(root.join(id));
            }
            Source::Legacy(id) => {
                let mut conn = db.conn.lock().unwrap();
                let tx = conn.transaction()?;
                if tx.execute(
                    "DELETE FROM pending_queue WHERE id=?1 AND audio_path=?2 AND claimed_until<?3",
                    rusqlite::params![id, item.files[0].to_str(), crate::now_ms()],
                )? == 0
                {
                    continue;
                }
                remove_audio(&item.files)?;
                tx.commit()?;
            }
        }
        total -= item.bytes;
        expired += 1;
    }
    Ok(expired)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Profile(PathBuf);
    impl Profile {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "dicta-retention-{}-{}-{}",
                std::process::id(),
                crate::now_ms(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::create_dir(path.join("sessions")).unwrap();
            fs::create_dir(path.join("queue")).unwrap();
            Self(path)
        }
        fn session(&self, db: &Database, id: &str, at: i64, status: &str) -> PathBuf {
            let dir = self.0.join("sessions").join(id);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("audio.pcm"), [0; 6]).unwrap();
            fs::write(dir.join("segment-0000.wav"), [0; 4]).unwrap();
            db.conn.lock().unwrap().execute("INSERT INTO dictation_sessions(id,status,created_at,config,text) VALUES (?1,?2,?3,'{}','preview')",rusqlite::params![id,status,at]).unwrap();
            dir
        }
    }
    impl Drop for Profile {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn ready_keeps_original_only_and_shares_the_budget_in_capture_order() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let old = p.session(&db, "1", 1, "ready");
        let pending = p.session(&db, "2", 2, "recoverable");
        let new = p.session(&db, "3", 3, "ready");
        db.save_result_once("1", "saved", None, "model", "transcription")
            .unwrap();
        // 6 + 10 + 6. Only the pending recording needs its segment for recovery.
        assert_eq!(prune(&db, &p.0, 22).unwrap(), 0);
        assert!(!old.join("segment-0000.wav").exists());
        assert!(old.join("audio.pcm").exists());
        assert!(pending.join("segment-0000.wav").exists());
        assert_eq!(prune(&db, &p.0, 21).unwrap(), 1);
        assert!(!old.join("audio.pcm").exists());
        assert_eq!(db.load_session("1").unwrap().unwrap().status, "ready");
        assert_eq!(
            db.load_result_for_source("1").unwrap().as_deref(),
            Some("saved")
        );
        assert_eq!(db.load_recoverable_sessions().unwrap().len(), 1);
        assert_eq!(prune(&db, &p.0, 6).unwrap(), 1);
        assert!(new.join("audio.pcm").exists());
        assert!(!pending.join("audio.pcm").exists());
        assert_eq!(
            db.load_result_for_source("2").unwrap().as_deref(),
            Some("preview")
        );
        assert_eq!(prune(&db, &p.0, 6).unwrap(), 0);
    }

    #[test]
    fn recovered_session_keeps_pcm_and_removes_duplicate_segments() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let dir = p.session(&db, "1", 1, "recoverable");
        assert!(db.claim_session("1").unwrap());
        db.update_session("1", "ready", 100, "done").unwrap();
        db.release_session("1").unwrap();
        assert_eq!(prune(&db, &p.0, 6).unwrap(), 0);
        assert!(dir.join("audio.pcm").exists());
        assert!(!dir.join("segment-0000.wav").exists());
    }

    #[test]
    fn oldest_whole_recording_expires_once_at_strict_boundary() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let old = p.session(&db, "9", 100, "incomplete");
        let new = p.session(&db, "1", 200, "recoverable");
        fs::write(old.join("export.wav"), [0; 11]).unwrap();
        assert_eq!(prune(&db, &p.0, 20).unwrap(), 0);
        assert_eq!(prune(&db, &p.0, 19).unwrap(), 1);
        assert!(old.join("export.wav").exists());
        assert!(!old.join("audio.pcm").exists());
        assert!(!old.join("segment-0000.wav").exists());
        assert!(new.join("audio.pcm").exists());
        assert_eq!(db.load_recoverable_sessions().unwrap().len(), 1);
        assert_eq!(
            db.load_result_for_source("9").unwrap().as_deref(),
            Some("preview")
        );
        assert!(!db.claim_session("9").unwrap());
        fs::write(old.join("audio.pcm"), [0; 2]).unwrap();
        prune(&db, &p.0, 100).unwrap();
        assert!(!old.join("audio.pcm").exists());
        assert_eq!(db.count_transcriptions().unwrap(), 1);
    }

    #[test]
    fn protects_active_claimed_and_text_only_and_preserves_existing_history() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let active = p.session(&db, "1", 1, "recording");
        let claimed = p.session(&db, "2", 2, "recoverable");
        assert!(db.claim_session("2").unwrap());
        p.session(&db, "3", 3, "recoverable");
        db.save_result_once("3", "original", None, "test-model", "partial")
            .unwrap();
        db.enqueue_item("text-prompt", None, Some("keep"), "model", 1)
            .unwrap();
        assert_eq!(prune(&db, &p.0, 0).unwrap(), 1);
        assert_eq!(
            db.load_result_for_source("3").unwrap().as_deref(),
            Some("original")
        );
        assert!(active.join("audio.pcm").exists() && claimed.join("audio.pcm").exists());
        assert_eq!(db.count_queue().unwrap(), 1);
    }

    #[test]
    fn failed_history_write_rolls_back_before_audio_deletion() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let original = p.session(&db, "1", 1, "recoverable");
        db.conn.lock().unwrap().execute_batch("CREATE TRIGGER no_space BEFORE INSERT ON transcriptions BEGIN SELECT RAISE(ABORT, 'full'); END;").unwrap();
        assert!(prune(&db, &p.0, 0).is_err());
        assert!(original.join("audio.pcm").exists());
        assert!(db.claim_session("1").unwrap());
    }

    #[test]
    fn legacy_queue_shares_budget_and_external_paths_are_never_deleted() {
        let db = Database::new(":memory:".into()).unwrap();
        let p = Profile::new();
        let wav = p.0.join("queue/old.wav");
        let external = p.0.join("outside.wav");
        for path in [&wav, &external] {
            fs::write(path, [0; 5]).unwrap();
            db.enqueue_item("audio", path.to_str(), None, "model", 1)
                .unwrap();
        }
        let new = p.session(&db, "1", 2, "recoverable");
        assert_eq!(prune(&db, &p.0, 10).unwrap(), 1);
        assert!(external.exists() && new.exists() && !wav.exists());
        assert_eq!(db.count_queue().unwrap(), 1);
    }
}
