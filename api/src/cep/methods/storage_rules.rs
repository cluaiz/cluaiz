//! `storage.*` for session stores: the named stores and the rules that pick a session's primary,
//! replicas and assets store (`<CLUAIZ_HOME>/config/storage.json`), sync state, and copying sessions
//! between stores (a primary switch, a pull from a replica on a new machine).
//!
//! Secrets (passwords in URLs, tokens, keys) are written once and never shown back: reads mask
//! them as `****`, and a `****` sent back keeps the stored value.

use crate::cep::CallCtx;
use cluaiz_agents::memory::backends::config::{self, Rule, StorageConfig, StoreSpec, FILES};
use cluaiz_agents::memory::backends::copy_session;
use cluaiz_agents::memory::{SessionFilter, EventStore};
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const MASK: &str = "****";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetStore {
    /// The store's name: 1 to 64 letters, digits, - or _ (`files` is the built-in store)
    name: String,
    /// `files`, `sql`, `document`, `objects` or `plugin`
    kind: String,
    /// Connection URL: `sqlite:C:/data/sessions.db`, `postgres://…`, `mysql://…`, `mongodb://…`, `s3://bucket/prefix`, `http://…` (plugin)
    #[serde(default)]
    url: Option<String>,
    /// Database name (document stores; default `cluaiz`)
    #[serde(default)]
    database: Option<String>,
    /// Bearer token (plugin stores)
    #[serde(default)]
    token: Option<String>,
    /// Object store options (keys, region, endpoint)
    #[serde(default)]
    options: BTreeMap<String, String>,
    /// Seconds a call waits to reach a remote database before it fails (default 3)
    #[serde(default)]
    connect_timeout_seconds: Option<u32>,
    /// Seconds calls fail at once after a failed call, while the outbox retries (default 15)
    #[serde(default)]
    down_for_seconds: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Name {
    /// The store's name
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetRule {
    /// `default`, `project` or `session`
    level: String,
    /// The project or session id (not for `default`)
    #[serde(default)]
    id: Option<String>,
    /// The rule; null removes a project or session rule (it then follows the next level)
    #[serde(default)]
    #[schemars(with = "Option<Value>")]
    rule: Option<Rule>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Copy {
    /// Store to copy from
    from: String,
    /// Store to copy to
    to: String,
    /// Only these sessions (all sessions of `from` when left out)
    #[serde(default)]
    session_ids: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Switch {
    /// The store that becomes the default primary
    to: String,
}

fn config_error(e: impl std::fmt::Display) -> CepError {
    CepError::invalid_params(format!("{e:#}"), Vec::new(), None)
}

fn masked(config: &StorageConfig) -> Value {
    let stores: BTreeMap<String, StoreSpec> = config.stores.iter().map(|(n, s)| (n.clone(), s.masked())).collect();
    json!({ "stores": stores, "default": config.default, "projects": config.projects, "sessions": config.sessions, "path": config::config_path() })
}

/// A masked value sent back keeps what is stored
fn unmask(new: &mut StoreSpec, old: Option<&StoreSpec>) {
    let Some(old) = old else { return };
    if new.token.as_deref() == Some(MASK) {
        new.token = old.token.clone();
    }
    for (key, value) in new.options.iter_mut() {
        if value == MASK {
            if let Some(stored) = old.options.get(key) {
                *value = stored.clone();
            }
        }
    }
    if let (Some(url), Some(old_url)) = (&new.url, &old.url) {
        if let (Ok(mut parsed), Ok(stored)) = (reqwest::Url::parse(url), reqwest::Url::parse(old_url)) {
            if parsed.password() == Some(MASK) {
                let _ = parsed.set_password(stored.password());
                new.url = Some(parsed.to_string());
            }
        }
    }
}

fn copy_checked(from: &dyn EventStore, to: &dyn EventStore, session: &str) -> anyhow::Result<usize> {
    let source = from.read(session)?;
    let target = to.read(session)?;
    anyhow::ensure!(source.skipped_lines == 0 && target.skipped_lines == 0, "Session log contains unreadable events");
    anyhow::ensure!(source.events.starts_with(&target.events), "Target session has a different event history");
    let added = copy_session(from, to, session)?;
    let copied = to.read(session)?;
    anyhow::ensure!(copied.skipped_lines == 0 && source.events == copied.events, "After the copy the stores have different event histories");
    Ok(added)
}

/// Copies sessions and checks every event in each copy
fn copy_all(from: &Arc<dyn EventStore>, to: &Arc<dyn EventStore>, sessions: Vec<String>, task: &cluaiz_cep::TaskHandle) -> Result<Value, CepError> {
    let total = sessions.len();
    let (mut copied, mut events, mut failed) = (0, 0usize, Vec::new());
    for (done, session) in sessions.iter().enumerate() {
        if task.is_cancelled() {
            return Err(CepError::cancelled());
        }
        let result = copy_checked(&**from, &**to, session);
        match result {
            Ok(added) => {
                copied += 1;
                events += added;
            }
            Err(e) => failed.push(json!({ "session_id": session, "error": format!("{e:#}") })),
        }
        task.progress(cluaiz_cep::Progress { done: done as u64 + 1, total: Some(total as u64), unit: Some("sessions".into()), message: None });
    }
    Ok(json!({ "sessions": total, "checked": copied, "events_added": events, "failed": failed }))
}

fn copy_records(from: &str, to: &str, current: &std::path::Path) -> Result<Value, CepError> {
    cluaiz_agents::memory::backends::copy_records::copy_with_extensions(from, to, Some(current), |kind, projects| {
        for extension in crate::cep::extensions::installed() {
            if let Some(rows) = extension.native_storage_rows(kind, projects)? { return Ok(Some(rows)); }
        }
        Ok(None)
    }, |kind, projects, rows| {
        for extension in crate::cep::extensions::installed() {
            if extension.restore_storage_rows(kind, projects, rows)? { return Ok(true); }
        }
        Ok(false)
    })
        .map_err(|e| CepError::conflict("copy_incomplete", format!("Records did not copy from '{from}' to '{to}': {e:#}")))
}

fn sessions_of(store: &Arc<dyn EventStore>, only: Option<Vec<String>>) -> Result<Vec<String>, CepError> {
    match only {
        Some(ids) => Ok(ids),
        None => Ok(store.list_sessions(&SessionFilter::default()).map_err(|e| CepError::unavailable("session_store_unavailable", format!("{e:#}")))?.into_iter().map(|h| h.id).collect()),
    }
}

fn open(name: &str) -> Result<Arc<dyn EventStore>, CepError> {
    config::named_store(name).map_err(|e| CepError::unavailable("session_store_unavailable", format!("Store '{name}': {e:#}")))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "storage.session_config",
            Meta::new(Scope::Read, "Session stores and storage rules, secrets masked").example(
                json!({}),
                json!({ "stores": { "team-pg": { "kind": "sql", "url": "postgres://user:****@db.example/sessions" } }, "default": { "primary": "files", "replicas": ["team-pg"] }, "projects": {}, "sessions": {} }),
            ),
            |_: CallCtx, _: Call, _: NoParams| async move {
                let config = StorageConfig::load().map_err(config_error)?;
                Ok(masked(&config))
            },
        )
        .add(
            "storage.set_store",
            Meta::new(Scope::Write, "Adds or changes a named session store; it is connected once before it is saved")
                .owner_only()
                .error(-32602, "invalid_params", "Bad name, kind or URL")
                .error(-32010, "session_store_unavailable", "The store could not be reached with these details")
                .example(json!({ "name": "local-db", "kind": "sql", "url": "sqlite:C:/Users/me/sessions.db" }), json!({ "name": "local-db", "saved": true })),
            |_: CallCtx, _: Call, p: SetStore| async move {
                tokio::task::spawn_blocking(move || {
                    let mut config = StorageConfig::load().map_err(config_error)?;
                    let mut spec = StoreSpec { kind: p.kind, url: p.url, database: p.database, token: p.token, options: p.options, connect_timeout_seconds: p.connect_timeout_seconds, down_for_seconds: p.down_for_seconds };
                    unmask(&mut spec, config.stores.get(&p.name));
                    spec.validate().map_err(config_error)?;
                    test_spec(&p.name, &spec)?;
                    config.stores.insert(p.name.clone(), spec);
                    config.save().map_err(config_error)?;
                    Ok(json!({ "name": p.name, "saved": true }))
                })
                .await
                .map_err(|_| CepError::internal("storage.set_store"))?
            },
        )
        .add(
            "storage.unset_store",
            Meta::new(Scope::Write, "Removes a named session store from the settings (its data stays where it is)")
                .owner_only()
                .error(-32005, "store_in_use", "A rule still names the store")
                .error(-32004, "store_not_found", "No store with that name")
                .example(json!({ "name": "team-pg" }), json!({ "name": "team-pg", "removed": true })),
            |_: CallCtx, _: Call, p: Name| async move {
                let mut config = StorageConfig::load().map_err(config_error)?;
                if config.stores.remove(&p.name).is_none() {
                    return Err(CepError::not_found("store_not_found", format!("No store '{}'", p.name)));
                }
                if config.check().is_err() {
                    return Err(CepError::conflict("store_in_use", format!("A rule still names '{}': change the rule first", p.name)));
                }
                config.save().map_err(config_error)?;
                Ok(json!({ "name": p.name, "removed": true }))
            },
        )
        .add(
            "storage.test_store",
            Meta::new(Scope::Read, "Connects to a named store and does one read")
                .error(-32010, "session_store_unavailable", "The store could not be reached")
                .example(json!({ "name": "team-pg" }), json!({ "name": "team-pg", "ok": true })),
            |_: CallCtx, _: Call, p: Name| async move {
                tokio::task::spawn_blocking(move || {
                    let config = StorageConfig::load().map_err(config_error)?;
                    let spec = config.spec(&p.name).ok_or_else(|| CepError::not_found("store_not_found", format!("No store '{}'", p.name)))?;
                    test_spec(&p.name, &spec)?;
                    Ok(json!({ "name": p.name, "ok": true }))
                })
                .await
                .map_err(|_| CepError::internal("storage.test_store"))?
            },
        )
        .add(
            "storage.set_rule",
            Meta::new(Scope::Write, "Sets which stores keep sessions: the Engine default, one project's sessions or one session")
                .owner_only()
                .error(-32602, "invalid_params", "Unknown level, missing id, or the rule names a store that does not exist")
                .example(json!({ "level": "session", "id": "c1", "rule": { "never_remote": true } }), json!({ "level": "session", "id": "c1", "resolved": { "primary": "files", "replicas": [], "assets": null } })),
            |_: CallCtx, _: Call, p: SetRule| async move {
                let mut config = StorageConfig::load().map_err(config_error)?;
                let id = || p.id.clone().filter(|i| !i.is_empty()).ok_or_else(|| CepError::invalid_params("`id` is needed for a project or session rule", Vec::new(), None));
                match (p.level.as_str(), p.rule) {
                    ("default", rule) => config.default = rule.unwrap_or_default(),
                    ("project", Some(rule)) => drop(config.projects.insert(id()?, rule)),
                    ("project", None) => drop(config.projects.remove(&id()?)),
                    ("session", Some(rule)) => drop(config.sessions.insert(id()?, rule)),
                    ("session", None) => drop(config.sessions.remove(&id()?)),
                    _ => return Err(CepError::invalid_params("`level` is default, project or session", Vec::new(), None)),
                }
                config.save().map_err(config_error)?;
                let resolved = match p.level.as_str() {
                    "session" => config::resolve_session(&id()?),
                    "project" => config.resolve("", Some(&id()?)),
                    _ => config.resolve("", None),
                };
                Ok(json!({ "level": p.level, "id": p.id, "resolved": resolved }))
            },
        )
        .add(
            "storage.sync_status",
            Meta::new(Scope::Read, "Where each replica stands and what waits in each shared event and record outbox").example(
                json!({}),
                json!({ "replicas": [{ "name": "team-pg", "last_synced": "2026-12-03T10:05:00.000Z", "last_error": null, "sessions_behind": 0, "events_behind": 0 }], "outboxes": {} }),
            ),
            |_: CallCtx, _: Call, _: NoParams| async move {
                let (replicas, outboxes) = config::sync_status();
                Ok(json!({ "replicas": replicas, "outboxes": outboxes }))
            },
        )
        .add(
            "storage.sync_now",
            Meta::new(Scope::Write, "Sends what waits for replicas and shared event and record outboxes now, as a task")
                .task()
                .example(json!({}), json!({ "task": { "task_id": "t_5f0c…", "status": "working" } })),
            |_: CallCtx, call: Call, _: NoParams| async move {
                call.start_task(move |_task| async move {
                    tokio::task::spawn_blocking(config::sync_now)
                    .await
                    .map_err(|_| CepError::internal("storage.sync_now"))?;
                    let (replicas, outboxes) = config::sync_status();
                    Ok(json!({ "replicas": replicas, "outboxes": outboxes }))
                })
            },
        )
        .add(
            "storage.copy",
            Meta::new(Scope::Write, "Copies sessions, and on a whole-store copy also notes, agents, projects, users and the other records, from one store to another and checks each copy, as a task (pull from a replica on a new machine)")
                .task()
                .owner_only()
                .error(-32010, "session_store_unavailable", "A store could not be reached")
                .example(json!({ "from": "team-pg", "to": "files" }), json!({ "task": { "task_id": "t_5f0c…", "status": "working" } })),
            |ctx: CallCtx, call: Call, p: Copy| async move {
                let current = ctx.state.current_workspace_dir.read().await.clone();
                call.start_task(move |task| async move {
                    tokio::task::spawn_blocking(move || {
                        let (from, to) = (open(&p.from)?, open(&p.to)?);
                        let whole = p.session_ids.is_none();
                        let sessions = sessions_of(&from, p.session_ids)?;
                        let mut report = copy_all(&from, &to, sessions, &task)?;
                        // A whole-store copy also moves notes, agents, projects and the other records
                        if whole { report["records"] = copy_records(&p.from, &p.to, &current)?; }
                        Ok(report)
                    })
                    .await
                    .map_err(|_| CepError::internal("storage.copy"))?
                })
            },
        )
        .add(
            "storage.switch_primary",
            Meta::new(Scope::Write, "Copies sessions and supported records, checks each session history, then makes the destination the default primary, as a task")
                .task()
                .owner_only()
                .error(-32602, "invalid_params", "The store does not exist or keeps blobs only")
                .error(-32005, "copy_incomplete", "A queue or copy check failed, or records could not copy. The primary did not change")
                .example(json!({ "to": "local-db" }), json!({ "task": { "task_id": "t_5f0c…", "status": "working" } })),
            |ctx: CallCtx, call: Call, p: Switch| async move {
                let current = ctx.state.current_workspace_dir.read().await.clone();
                let config = StorageConfig::load().map_err(config_error)?;
                let mut next = config.clone();
                let old = config.default.primary.clone().unwrap_or_else(|| FILES.to_string());
                next.default.primary = Some(p.to.clone());
                next.default.replicas.retain(|r| r != &p.to);
                next.check().map_err(config_error)?;
                let from_files = old == FILES;
                let to_files = p.to == FILES;
                call.start_task(move |task| async move {
                    tokio::task::spawn_blocking(move || {
                        config::flush_outbox(&old).map_err(|e| CepError::conflict("copy_incomplete", format!("The source queue could not be sent; the primary stays '{old}': {e:#}")))?;
                        config::flush_outbox(&p.to).map_err(|e| CepError::conflict("copy_incomplete", format!("The target queue could not be sent; the primary stays '{old}': {e:#}")))?;
                        let (from, to) = (open(&old)?, open(&p.to)?);
                        let sessions = sessions_of(&from, None)?;
                        let mut report = copy_all(&from, &to, sessions, &task)?;
                        if report["failed"].as_array().is_some_and(|f| !f.is_empty()) {
                            return Err(CepError::conflict("copy_incomplete", format!("Some sessions did not copy; the primary stays '{old}': {}", report["failed"])));
                        }
                        report["records"] = copy_records(&old, &p.to, &current)?;
                        if (from_files || to_files) && report["records"]["not_copied"].as_array().is_some_and(|kinds| !kinds.is_empty()) {
                            return Err(CepError::conflict("copy_incomplete", format!("Some native record kinds were not copied; the primary stays '{old}': {}", report["records"]["not_copied"])));
                        }
                        if task.is_cancelled() { return Err(CepError::cancelled()); }
                        // The old store is kept until the user removes it
                        next.save().map_err(config_error)?;
                        Ok(json!({ "from": old, "to": p.to, "copy": report, "switched": true }))
                    })
                    .await
                    .map_err(|_| CepError::internal("storage.switch_primary"))?
                })
            },
        );
}

/// Opens a store and does one read (objects: one write and read of a small blob)
fn test_spec(name: &str, spec: &StoreSpec) -> Result<(), CepError> {
    let fail = |e: anyhow::Error| CepError::unavailable("session_store_unavailable", format!("Store '{name}': {e:#}"));
    if spec.kind == "objects" {
        use cluaiz_agents::memory::backends::BlobStore;
        let blobs = cluaiz_agents::memory::backends::objects::ObjectBlobs::connect(spec.url.as_deref().unwrap_or_default(), &spec.options).map_err(fail)?;
        let (_, hex) = cluaiz_agents::memory::backends::blob_reference(b"cluaiz store check");
        blobs.put(&hex, b"cluaiz store check").map_err(fail)?;
        blobs.get(&hex).map_err(fail)?;
        return Ok(());
    }
    let store = config::open_store(name, spec).map_err(fail)?;
    store.last_seq("cluaiz-store-check").map_err(fail)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_agents::memory::{JsonlStore, NewEvent};

    #[test]
    fn test_copy_refuses_divergent_session_even_at_the_same_length() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let from = JsonlStore::new(home.path().join("source"));
        let to = JsonlStore::new(home.path().join("target"));
        let event = |text| NewEvent::new("message", json!({"role": "user", "text": text}));
        from.append("chat", vec![event("first"), event("source second")])?;
        assert_eq!(copy_checked(&from, &to, "chat")?, 2);
        assert_eq!(copy_checked(&from, &to, "chat")?, 0);

        from.append("chat", vec![event("source third")])?;
        to.append("chat", vec![event("target third")])?;
        let before = to.read("chat")?.events;
        assert!(copy_checked(&from, &to, "chat").is_err());
        assert_eq!(to.read("chat")?.events, before);
        Ok(())
    }
}
