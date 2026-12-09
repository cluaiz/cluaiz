//! Values one automation keeps between runs: the paths `changed` / `previous` read, and the outputs of
//! steps with an `idempotency_key` (kept at least 24 hours). Kept apart from runs, so retention
//! does not remove them.

use crate::journal::Paths;
use serde_json::{json, Map, Value};
use std::path::PathBuf;

/// How long an idempotency key is remembered (*proposed*: 24 hours)
const KEY_KEPT_MS: i64 = 24 * 3_600_000;

pub(crate) fn file(paths: &Paths, project: &str, automation: &str, name: &str) -> PathBuf {
    paths.state_dir(project, automation).join(name)
}

pub(crate) fn read_map(path: &PathBuf) -> Map<String, Value> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Runs and triggers of the same automation write these files one at a time
pub(crate) use crate::store::WRITING;

pub(crate) fn kept(paths: &Paths, project: &str, automation: &str, name: &str) -> std::io::Result<Map<String, Value>> {
    paths.read_state(project, automation, name)?.map(|text| serde_json::from_str(&text).map_err(std::io::Error::other)).unwrap_or_else(|| Ok(Map::new()))
}

pub(crate) fn keep(paths: &Paths, project: &str, automation: &str, name: &str, map: &Map<String, Value>) -> std::io::Result<()> {
    paths.write_state(project, automation, name, &serde_json::to_string(map).map_err(std::io::Error::other)?)
}

pub(crate) fn unavailable(error: std::io::Error) -> crate::AutomationError { crate::AutomationError::new(crate::Kind::Unavailable, format!("Automation state: {error}")) }

pub(crate) fn write_map(path: &PathBuf, map: &Map<String, Value>) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let temporary = path.with_extension("tmp");
    if std::fs::write(&temporary, serde_json::to_vec(map).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

pub fn previous(paths: &Paths, project: &str, automation: &str) -> std::io::Result<Map<String, Value>> {
    let _guard = crate::store::lock();
    kept(paths, project, automation, "previous.json")
}

/// After a succeeded run: the values its `changed` / `previous` paths had
pub fn keep_previous(paths: &Paths, project: &str, automation: &str, watched: &[(String, Value)]) -> std::io::Result<()> {
    if watched.is_empty() {
        return Ok(());
    }
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = kept(paths, project, automation, "previous.json")?;
    for (key, value) in watched {
        map.insert(key.clone(), value.clone());
    }
    keep(paths, project, automation, "previous.json", &map)
}

/// The output of a step that already succeeded with this key, if it is still remembered
pub fn idempotent_output(paths: &Paths, project: &str, automation: &str, key: &str) -> std::io::Result<Option<Value>> {
    let _guard = crate::store::lock();
    let map = kept(paths, project, automation, "idempotency.json")?;
    let Some((entry, at)) = map.get(key).and_then(|entry| entry.get("at_ms").and_then(Value::as_i64).map(|at| (entry, at))) else { return Ok(None); };
    Ok((chrono::Utc::now().timestamp_millis() - at < KEY_KEPT_MS).then(|| entry.get("output").cloned().unwrap_or(Value::Null)))
}

pub fn keep_idempotent(paths: &Paths, project: &str, automation: &str, key: &str, output: &Value) -> std::io::Result<()> {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = kept(paths, project, automation, "idempotency.json")?;
    let now = chrono::Utc::now().timestamp_millis();
    map.retain(|_, entry| entry.get("at_ms").and_then(Value::as_i64).is_some_and(|at| now - at < KEY_KEPT_MS));
    map.insert(key.to_string(), json!({ "at_ms": now, "output": output }));
    keep(paths, project, automation, "idempotency.json", &map)
}
