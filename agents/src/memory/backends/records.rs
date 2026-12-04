//! Users, organisations and activity in the database stores. The files under `memory/` stay the
//! source here (`users/<id>/user.json`, `orgs/<id>/org.json`, `activity/<month>/<day>.jsonl`); every
//! database store the default rule names (primary and replicas, not `files`, not object stores)
//! gets a copy as records (`Backend::put_record`): kind `user`, `org` or `activity`, the id, the
//! organisation it belongs to and its JSON. A background thread sends what changed after each change
//! and once a minute, so a store that was down catches up; records replace by id, so sending one
//! twice is harmless.
//!
//! What was sent is kept per store in `memory/outbox/_records/<store>.json`: the time of the last
//! pass for users and organisations (files changed after it are sent again) and the time of the last
//! activity line sent.

use super::config::{StorageConfig, StoreSpec, FILES};
use super::document::DocumentBackend;
use super::plugin::PluginBackend;
use super::sql::SqlBackend;
use super::Backend;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, LazyLock, Mutex, Once};
use std::time::Duration;

/// A pass also runs this often without a change (catch-up after a store was down)
const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct RecordsStatus {
    pub store: String,
    pub last_synced: Option<String>,
    pub last_error: Option<String>,
    /// Records sent in the last pass
    pub sent: usize,
}

static WAKE: LazyLock<(Mutex<bool>, Condvar)> = LazyLock::new(|| (Mutex::new(false), Condvar::new()));
static STATUS: LazyLock<Mutex<BTreeMap<String, RecordsStatus>>> = LazyLock::new(Default::default);
static OPEN: LazyLock<Mutex<BTreeMap<String, (StoreSpec, Arc<dyn Backend>)>>> = LazyLock::new(Default::default);
static START: Once = Once::new();

/// A user, organisation or activity line changed: a pass runs soon
pub fn changed() {
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("cluaiz-records".into()).spawn(sender);
    });
    let (flag, wake) = &*WAKE;
    *flag.lock().unwrap_or_else(|e| e.into_inner()) = true;
    wake.notify_one();
}

fn sender() {
    loop {
        {
            let (flag, wake) = &*WAKE;
            let mut pending = flag.lock().unwrap_or_else(|e| e.into_inner());
            if !*pending {
                pending = wake.wait_timeout(pending, EVERY).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
            }
            *pending = false;
        }
        // Several changes close together go in one pass
        std::thread::sleep(Duration::from_millis(500));
        sync_now();
    }
}

/// Where each store stands
pub fn status() -> Vec<RecordsStatus> {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
}

/// The database stores the default rule names
fn targets(config: &StorageConfig) -> Vec<(String, StoreSpec)> {
    let rule = &config.default;
    rule.primary.iter().chain(rule.replicas.iter()).filter(|name| name.as_str() != FILES).filter_map(|name| Some((name.clone(), config.spec(name)?))).filter(|(_, spec)| matches!(spec.kind.as_str(), "sql" | "document" | "plugin")).collect()
}

fn backend(name: &str, spec: &StoreSpec) -> Result<Arc<dyn Backend>> {
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((known, backend)) = open.get(name) {
        if known == spec {
            return Ok(backend.clone());
        }
    }
    let url = spec.url.as_deref().unwrap_or_default();
    let backend: Arc<dyn Backend> = match spec.kind.as_str() {
        "sql" => Arc::new(SqlBackend::connect(url, spec.connect_timeout())?),
        "document" => Arc::new(DocumentBackend::connect(url, spec.database.as_deref(), spec.connect_timeout())?),
        "plugin" => Arc::new(PluginBackend::connect(url, spec.token.as_deref())?),
        other => anyhow::bail!("The store kind '{other}' keeps no records"),
    };
    open.insert(name.to_string(), (spec.clone(), backend.clone()));
    Ok(backend)
}

fn cursor_path(store: &str) -> PathBuf {
    crate::memory::memory_root().join("outbox").join("_records").join(format!("{store}.json"))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn modified(path: &std::path::Path) -> String {
    std::fs::metadata(path).and_then(|m| m.modified()).map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)).unwrap_or_default()
}

/// Every `<root>/<id>/<file>` with its id and text, changed after `since`
fn changed_files(root: PathBuf, file: &str, since: &str) -> Vec<(String, String)> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.path().join(file)))
        .filter(|(_, path)| path.is_file() && modified(path).as_str() > since)
        .filter_map(|(id, path)| Some((id, std::fs::read_to_string(path).ok()?)))
        .collect()
}

/// One pass to every store; returns how many records were sent
pub fn sync_now() -> usize {
    let config = match StorageConfig::load() {
        Ok(config) => config,
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Records not sent: {:#}", e);
            return 0;
        }
    };
    let mut total = 0;
    for (name, spec) in targets(&config) {
        let result = backend(&name, &spec).and_then(|b| send(&name, b.as_ref()));
        let mut status = STATUS.lock().unwrap_or_else(|e| e.into_inner());
        let entry = status.entry(name.clone()).or_insert_with(|| RecordsStatus { store: name.clone(), ..Default::default() });
        match result {
            Ok(sent) => {
                total += sent;
                entry.sent = sent;
                entry.last_synced = Some(now());
                entry.last_error = None;
            }
            Err(e) => entry.last_error = Some(format!("{e:#}")),
        }
    }
    total
}

fn send(store: &str, backend: &dyn Backend) -> Result<usize> {
    let path = cursor_path(store);
    let cursor: Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}));
    let files_since = cursor["files"].as_str().unwrap_or_default().to_string();
    let activity_since = cursor["activity"].as_str().unwrap_or_default().to_string();
    let started = now();
    let mut sent = 0;
    let root = crate::memory::memory_root();
    for (id, text) in changed_files(root.join("users"), "user.json", &files_since) {
        let user: Value = serde_json::from_str(&text).with_context(|| format!("users/{id}/user.json"))?;
        backend.put_record("user", &id, &crate::memory::directory::personal_org(&id), &user.to_string())?;
        sent += 1;
    }
    for (id, text) in changed_files(root.join("orgs"), "org.json", &files_since) {
        let org: Value = serde_json::from_str(&text).with_context(|| format!("orgs/{id}/org.json"))?;
        backend.put_record("org", &id, &id, &org.to_string())?;
        sent += 1;
    }
    let mut last_line = activity_since.clone();
    let months = std::fs::read_dir(root.join("activity")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    let mut days: Vec<PathBuf> = months.flat_map(|m| std::fs::read_dir(m).into_iter().flatten().flatten().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect();
    days.sort();
    for day in days {
        // A day file holds lines of that day only: skip days before the cursor's day
        let name = day.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if !activity_since.is_empty() && name.as_str() < activity_since.get(..10).unwrap_or_default() {
            continue;
        }
        for line in std::fs::read_to_string(&day).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
            let ts = line["ts"].as_str().unwrap_or_default().to_string();
            if ts <= activity_since {
                continue;
            }
            let id = line["id"].as_str().map(str::to_string).unwrap_or_else(|| format!("act_{ts}"));
            backend.put_record("activity", &id, line["org"].as_str().unwrap_or_default(), &line.to_string())?;
            sent += 1;
            if ts > last_line {
                last_line = ts;
            }
        }
    }
    std::fs::create_dir_all(path.parent().context("records folder")?)?;
    std::fs::write(&path, serde_json::to_vec_pretty(&json!({ "files": started, "activity": last_line }))?)?;
    Ok(sent)
}
