//! Discover the same nested session stems used when queueing agent and automation events.
use super::{Shared, RECORDS};
use anyhow::{Context, Result};
use std::path::Path;

impl Shared {
    /// Background delivery skips inaccessible entries. An offline switch must see every queue.
    pub(super) fn queued_sessions(&self, strict: bool) -> Result<Vec<String>> {
        let mut sessions = Vec::new();
        let mut pending = vec![(self.dir.clone(), 0)];
        while let Some((parent, depth)) = pending.pop() {
            let entries = match std::fs::read_dir(&parent) {
                Ok(entries) => entries,
                Err(e) if !strict || e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            for entry in entries {
                let inspect = || -> Result<()> {
                    let entry = entry?;
                    if !entry.file_type()?.is_dir() { return Ok(()); }
                    let path = entry.path();
                    if depth < 10 {
                        for kind in ["agents", "runs"] {
                            let child = path.join(kind);
                            if child.try_exists()? && child.symlink_metadata()?.is_dir() {
                                pending.push((child, depth + 1));
                            }
                        }
                    }
                    if path.join("pending.jsonl").try_exists()? {
                        sessions.push(self.queue_id(&path)?);
                    }
                    Ok(())
                };
                let result = inspect();
                if strict { result?; }
            }
        }
        Ok(sessions)
    }

    fn queue_id(&self, path: &Path) -> Result<String> {
        if path == self.session_dir(RECORDS) { return Ok(RECORDS.to_owned()); }
        let session = std::fs::read_to_string(path.join("session")).context("Queued session has no readable session id")?;
        anyhow::ensure!(path == self.session_dir(&session), "Queued session id does not match its folder");
        Ok(session)
    }
}
