//! A session's KV cache on disk: llama-server's `--slot-save-path`, managed per session by the engine.
//! After an answer the session's KV cache is written to `memory/sessions/<session>/kv/memory.kv` (+ media
//! layout and a JSON record); when that session continues after another session, a model reload or a restart, the
//! KV is read back instead of processing the whole history again. Records carry the exact model
//! and context they were made with, so a different model or context never restores them.

use cluaiz_core::{SessionKvSettings, EnvironmentManager};
use llama_engine::native::session::NativeSession;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One session's saved KV, as listed by the API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionKvRecord {
    pub session_id: String,
    /// Model file the KV belongs to
    pub model: String,
    /// Exact model file + load settings + KV type; must match to restore
    pub key: String,
    /// Text tokens held (0 for a session with images or audio, which keeps a chunk layout)
    pub tokens: usize,
    /// KV positions the session fills; a context at least this large can restore it
    #[serde(default)]
    pub positions: usize,
    /// Disk used by the session's KV files
    pub bytes: u64,
    /// Unix seconds
    pub saved_at: u64,
    pub last_used: u64,
}

/// Disk used by saved session KV caches, newest use first.
#[derive(Debug, Clone, Serialize)]
pub struct SessionKvUsage {
    pub bytes: u64,
    pub sessions: Vec<SessionKvRecord>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Where a session's saved KV lives: inside the session's own folder,
/// `<cluaiz home>/memory/sessions/<session>/kv/memory.*`, so a session keeps everything in one place
/// and deleting the session deletes its KV.
fn base_of(session_id: &str) -> PathBuf {
    EnvironmentManager::current().session_dir(session_id).join("kv").join("memory")
}

/// The folder that holds every session's folder (each session's saved KV is in its `kv/`)
pub fn directory() -> PathBuf {
    sessions_root()
}

fn sessions_root() -> PathBuf {
    EnvironmentManager::current().global_dir.join("memory").join("sessions")
}

fn files(base: &Path) -> [PathBuf; 4] {
    [
        base.with_extension("kv"),
        base.with_extension("layout.json"),
        base.with_extension("ckpt"),
        base.with_extension("json"),
    ]
}

fn read_record(base: &Path) -> Option<SessionKvRecord> {
    serde_json::from_slice(&std::fs::read(base.with_extension("json")).ok()?).ok()
}

/// The identity a saved KV must match: model file (path, size, modification time), the load
/// settings fingerprint and the KV type llama.cpp created. The context size may differ (Auto sizes it
/// by free memory): llama.cpp restores a sequence into any context with room for its positions.
pub fn memory_key(load_key: &str, model_path: &str, kv_type: &str) -> String {
    let file = std::fs::metadata(model_path)
        .map(|m| {
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{}:{}", m.len(), modified)
        })
        .unwrap_or_default();
    format!("{load_key}|file={file}|kv={kv_type}")
}

/// Saves the session's KV, then keeps the folder within the age and disk limits.
pub fn save(
    session: &NativeSession,
    session_id: &str,
    tokens: &[i32],
    positions: usize,
    key: &str,
    model: &str,
    settings: &SessionKvSettings,
) -> anyhow::Result<u64> {
    let base = base_of(session_id);
    std::fs::create_dir_all(base.parent().unwrap_or(&base))?;
    session.save_memory(&base, tokens)?;
    let bytes = files(&base)
        .iter()
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| m.len())
        .sum();
    let time = now();
    let record = SessionKvRecord {
        session_id: session_id.to_owned(),
        model: model.to_owned(),
        key: key.to_owned(),
        tokens: tokens.len(),
        positions,
        bytes,
        saved_at: time,
        last_used: time,
    };
    std::fs::write(
        base.with_extension("json"),
        serde_json::to_vec_pretty(&record)?,
    )?;
    enforce_limits(settings, Some(session_id));
    Ok(bytes)
}

/// Restores the session's KV when a record for exactly this model exists and fits the context. Returns
/// its text token list, or None when there is nothing to restore (the history is processed instead).
pub fn restore(
    session: &mut NativeSession,
    session_id: &str,
    key: &str,
) -> anyhow::Result<Option<Vec<i32>>> {
    let base = base_of(session_id);
    let Some(mut record) = read_record(&base) else {
        return Ok(None);
    };
    if record.session_id != session_id
        || record.key != key
        || record.positions >= session.context_tokens() as usize
    {
        return Ok(None);
    }
    let tokens = session.restore_memory(&base)?;
    record.last_used = now();
    std::fs::write(
        base.with_extension("json"),
        serde_json::to_vec_pretty(&record)?,
    )?;
    Ok(Some(tokens))
}

/// Sessions with a saved KV and the disk they use.
pub fn usage() -> SessionKvUsage {
    let mut sessions: Vec<SessionKvRecord> = std::fs::read_dir(sessions_root())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("kv").join("memory"))
        .filter_map(|base| read_record(&base))
        .collect();
    sessions.sort_by(|a, b| b.last_used.cmp(&a.last_used));
    SessionKvUsage {
        bytes: sessions.iter().map(|c| c.bytes).sum(),
        sessions,
    }
}

/// Deletes one session's saved KV; true when something was deleted.
pub fn delete(session_id: &str) -> bool {
    let base = base_of(session_id);
    let removed = files(&base)
        .iter()
        .map(|f| std::fs::remove_file(f).is_ok())
        .fold(false, |any, removed| any || removed);
    if let Some(dir) = base.parent() {
        let _ = std::fs::remove_dir(dir);
    }
    removed
}

/// Deletes every session's saved KV; returns how many.
pub fn clear() -> usize {
    usage().sessions.iter().filter(|c| delete(&c.session_id)).count()
}

/// Deletes saved KV unused for longer than `max_age_days`, then the least recently used ones until
/// the folder fits `max_disk_gb`. `keep` (the session just saved) goes last.
pub fn enforce_limits(settings: &SessionKvSettings, keep: Option<&str>) {
    let mut sessions = usage().sessions;
    if settings.max_age_days > 0 {
        let oldest = now().saturating_sub(u64::from(settings.max_age_days) * 86_400);
        sessions.retain(|c| {
            let expired = c.last_used < oldest && Some(c.session_id.as_str()) != keep;
            if expired {
                delete(&c.session_id);
            }
            !expired
        });
    }
    let limit = (settings.max_disk_gb.max(0.0) * cluaiz_core::GIB_F64) as u64;
    let mut total: u64 = sessions.iter().map(|c| c.bytes).sum();
    // usage() lists newest first; evict from the end, the just-saved session only if alone over the limit
    sessions.sort_by_key(|c| (Some(c.session_id.as_str()) == keep, c.last_used));
    for c in &sessions {
        if total <= limit {
            break;
        }
        if delete(&c.session_id) {
            tracing::info!(
                "💾 [SessionKv] Removed the saved KV of session {} ({} bytes) to stay within {:.1} GB",
                c.session_id,
                c.bytes,
                settings.max_disk_gb
            );
            total = total.saturating_sub(c.bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_changes_with_model_settings_and_kv_type() {
        let a = memory_key("m|s", "missing.gguf", "Kv8");
        assert_ne!(a, memory_key("m|s2", "missing.gguf", "Kv8"));
        assert_ne!(a, memory_key("m|s", "missing.gguf", "Kv16"));
    }
}
