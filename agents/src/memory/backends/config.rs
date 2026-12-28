//! Which store a session uses: stores are named once in `<CLUAIZ_HOME>/config/storage.json`, and a
//! rule picks the primary, the replicas and the assets store at three levels, nearest wins: a single
//! session, then its project, then the Engine default. With no file, every session uses the files store
//! (`files`), as before.
//!
//! ```json
//! {
//!   "stores": {
//!     "local-db": { "kind": "sql", "url": "sqlite:///C:/data/sessions.db" },
//!     "team-pg":  { "kind": "sql", "url": "postgres://user:pass@host/db" },
//!     "mongo":    { "kind": "document", "url": "mongodb://host", "database": "cluaiz" },
//!     "bucket":   { "kind": "objects", "url": "s3://bucket/prefix", "options": { "aws_region": "eu-west-1" } },
//!     "mine":     { "kind": "plugin", "url": "http://127.0.0.1:9100/rpc", "token": "…" }
//!   },
//!   "default":  { "primary": "files", "replicas": ["team-pg"] },
//!   "projects": { "<project id>": { "primary": "local-db" } },
//!   "sessions":    { "<session id>": { "never_remote": true } }
//! }
//! ```
//!
//! `files` always exists (the built-in event log). `never_remote` keeps a session on this machine: its
//! primary and replicas are only local stores (files, SQLite). A session's project comes from
//! `memory/routes.json` (session id → project id), written when a request names the project; it holds
//! only ids, so it stays on this machine even when files are switched off for sessions.

use super::document::DocumentBackend;
use super::mirror::{Mirror, ReplicaStatus};
use super::objects::ObjectBlobs;
use super::outbox::{Outbox, OutboxStatus};
use super::plugin::PluginBackend;
use super::sql::SqlBackend;
use super::{BlobStore, Generic, WithAssets};
use crate::memory::store::{EventStore, JsonlStore};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

/// The built-in files store
pub const FILES: &str = "files";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreSpec {
    /// `files`, `sql`, `document`, `objects` (blobs only) or `plugin`
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Database name (document stores)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// Bearer token (plugin stores)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Object store options (keys, region, endpoint), named as the object_store crate names them
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// How long a call waits to reach a remote database (SQL, document) before it fails, in seconds
    /// (default [`DEFAULT_CONNECT_TIMEOUT_SECONDS`]). The outbox keeps the write either way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_timeout_seconds: Option<u32>,
    /// After a failed call, how long calls answer "unavailable" at once instead of waiting for the
    /// network again, in seconds (default [`DEFAULT_DOWN_FOR_SECONDS`]); the outbox keeps retrying
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down_for_seconds: Option<u32>,
}

/// Default of `connect_timeout_seconds`
pub const DEFAULT_CONNECT_TIMEOUT_SECONDS: u32 = 3;
/// Default of `down_for_seconds`
pub const DEFAULT_DOWN_FOR_SECONDS: u32 = 15;

/// A seconds setting: its value when it is 1 or more, else the default (0 is refused by `validate`)
fn seconds(value: Option<u32>, default: u32) -> std::time::Duration {
    std::time::Duration::from_secs(u64::from(value.filter(|v| *v > 0).unwrap_or(default)))
}

impl StoreSpec {
    /// On this machine: files and SQLite. Everything else is reached over the network.
    pub fn is_local(&self) -> bool {
        self.kind == "files" || (self.kind == "sql" && self.url.as_deref().is_some_and(|u| u.to_ascii_lowercase().starts_with("sqlite:")))
    }

    /// Where a store keeps its data on this machine: the folder of an object store, or the database of a SQLite
    /// store and the files SQLite writes beside it
    pub fn local_files(&self) -> Vec<PathBuf> {
        let url = self.url.as_deref().unwrap_or_default();
        if self.kind == "objects" {
            return url::Url::parse(url).ok().filter(|url| url.scheme() == "file").and_then(|url| url.to_file_path().ok()).into_iter().collect();
        }
        if self.kind != "sql" || !self.is_local() {
            return Vec::new();
        }
        let url = super::sql::sqlite_url(url);
        let path = url.trim_start_matches("sqlite:").trim_start_matches("//").split('?').next().unwrap_or_default();
        let decoded = url::Url::parse(&format!("file:///{}", path.trim_start_matches('/'))).ok().and_then(|url| url.to_file_path().ok());
        let named = [Some(PathBuf::from(path)), decoded].into_iter().flatten().filter_map(|path| std::path::absolute(path).ok());
        named.flat_map(|path| ["", "-wal", "-shm", "-journal"].map(|end| PathBuf::from(format!("{}{end}", path.display())))).collect()
    }

    /// The spec with secrets hidden: passwords in URLs, tokens and option values with key/secret in their name
    pub fn masked(&self) -> Self {
        let mut spec = self.clone();
        if let Some(url) = &spec.url {
            if let Ok(mut parsed) = url::Url::parse(url) {
                if parsed.password().is_some() {
                    let _ = parsed.set_password(Some("****"));
                    spec.url = Some(parsed.to_string());
                }
            }
        }
        if spec.token.is_some() {
            spec.token = Some("****".into());
        }
        for (key, value) in spec.options.iter_mut() {
            let k = key.to_ascii_lowercase();
            if k.contains("secret") || k.contains("key") || k.contains("token") || k.contains("password") || k.contains("sas") {
                *value = "****".into();
            }
        }
        spec
    }

    /// `connect_timeout_seconds`, or its default
    pub fn connect_timeout(&self) -> std::time::Duration {
        seconds(self.connect_timeout_seconds, DEFAULT_CONNECT_TIMEOUT_SECONDS)
    }

    /// `down_for_seconds`, or its default
    pub fn down_for(&self) -> std::time::Duration {
        seconds(self.down_for_seconds, DEFAULT_DOWN_FOR_SECONDS)
    }

    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(self.connect_timeout_seconds != Some(0), "`connect_timeout_seconds` is 1 or more");
        anyhow::ensure!(self.down_for_seconds != Some(0), "`down_for_seconds` is 1 or more");
        match self.kind.as_str() {
            "files" => Ok(()),
            "sql" => super::sql::Dialect::of(self.url.as_deref().context("A SQL store needs a url")?).map(|_| ()),
            "document" => {
                let url = self.url.as_deref().context("A document store needs a url")?;
                anyhow::ensure!(url.starts_with("mongodb://") || url.starts_with("mongodb+srv://"), "A document store url starts with mongodb:// or mongodb+srv://");
                Ok(())
            }
            "objects" => url::Url::parse(self.url.as_deref().context("An object store needs a url")?).map(|_| ()).context("Not an object store URL"),
            "plugin" => {
                let url = url::Url::parse(self.url.as_deref().context("A plugin store needs a url")?).context("Not a plugin URL")?;
                anyhow::ensure!(matches!(url.scheme(), "http" | "https"), "A plugin store url starts with http:// or https://");
                Ok(())
            }
            other => anyhow::bail!("Unknown store kind '{other}': files, sql, document, objects or plugin"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replicas: Vec<String>,
    /// Store for blobs (attachments, long text); the primary's own when absent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<String>,
    /// The session never leaves this machine
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_remote: bool,
    /// `remote_cache`: with a remote primary, keep a local copy of a session while it is in use
    /// and remove it once the session is idle and the remote store has every event of it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_cache: Option<bool>,
    /// Seconds without use after which a cached session is closed (default 1800)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_idle_seconds: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    #[serde(default)]
    pub stores: BTreeMap<String, StoreSpec>,
    #[serde(default)]
    pub default: Rule,
    #[serde(default)]
    pub projects: BTreeMap<String, Rule>,
    #[serde(default)]
    pub sessions: BTreeMap<String, Rule>,
}

/// What a session resolves to
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Resolved {
    pub primary: String,
    pub replicas: Vec<String>,
    pub assets: Option<String>,
    /// `remote_cache`: seconds a local copy stays after the last use (remote primaries only)
    pub cache_idle_seconds: Option<u32>,
}

pub fn config_path() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().global_dir.join("config").join("storage.json")
}

fn routes_path() -> PathBuf {
    crate::memory::memory_root().join("routes.json")
}

impl StorageConfig {
    pub fn load() -> Result<Self> {
        match std::fs::read(config_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("storage.json is not valid"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Checks the whole config, then writes it through a temp file
    pub fn save(&self) -> Result<()> {
        self.check()?;
        let path = config_path();
        std::fs::create_dir_all(path.parent().context("config folder")?)?;
        let temp = path.with_extension("json.part");
        std::fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&temp, &path)?;
        reset();
        Ok(())
    }

    pub fn spec(&self, name: &str) -> Option<StoreSpec> {
        if name == FILES {
            return Some(self.stores.get(FILES).cloned().unwrap_or(StoreSpec { kind: "files".into(), ..Default::default() }));
        }
        self.stores.get(name).cloned()
    }

    /// Every store named by a rule exists and fits its place
    pub fn check(&self) -> Result<()> {
        for (name, spec) in &self.stores {
            anyhow::ensure!(!name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "A store name is 1 to 64 letters, digits, - or _: '{name}'");
            spec.validate().with_context(|| format!("Store '{name}'"))?;
            anyhow::ensure!(name != FILES || spec.kind == "files", "The name 'files' is the built-in files store");
        }
        let rules = std::iter::once(("default", &self.default)).chain(self.projects.values().map(|r| ("project", r))).chain(self.sessions.values().map(|r| ("session", r)));
        for (level, rule) in rules {
            for name in rule.primary.iter().chain(rule.replicas.iter()) {
                let spec = self.spec(name).with_context(|| format!("A {level} rule names the store '{name}', which does not exist"))?;
                anyhow::ensure!(spec.kind != "objects", "The object store '{name}' keeps blobs only: use it as assets");
            }
            if let Some(name) = &rule.assets {
                self.spec(name).with_context(|| format!("A {level} rule names the store '{name}', which does not exist"))?;
            }
            if let Some(primary) = &rule.primary {
                anyhow::ensure!(!rule.replicas.contains(primary), "The primary '{primary}' cannot also be a replica");
            }
        }
        Ok(())
    }

    /// The rule for a session: its own, else its project's, else the default
    pub fn resolve(&self, session: &str, project: Option<&str>) -> Resolved {
        let rule = self.sessions.get(session).or_else(|| project.and_then(|p| self.projects.get(p))).unwrap_or(&self.default);
        let base = &self.default;
        let primary = rule.primary.clone().or_else(|| base.primary.clone()).unwrap_or_else(|| FILES.to_string());
        let replicas = if rule.primary.is_some() || !rule.replicas.is_empty() || rule.never_remote { rule.replicas.clone() } else { base.replicas.clone() };
        let assets = rule.assets.clone().or_else(|| if rule.primary.is_some() { None } else { base.assets.clone() });
        let cache = rule.local_cache.or(base.local_cache).unwrap_or(false);
        let idle = rule.cache_idle_seconds.or(base.cache_idle_seconds).unwrap_or(super::cache::DEFAULT_IDLE_SECONDS);
        let remote = self.spec(&primary).is_some_and(|s| !s.is_local());
        let mut resolved = Resolved { primary, replicas, assets, cache_idle_seconds: (cache && remote && !rule.never_remote).then_some(idle) };
        if rule.never_remote {
            let local = |name: &String| self.spec(name).is_some_and(|s| s.is_local());
            if !local(&resolved.primary) {
                resolved.primary = FILES.to_string();
            }
            resolved.replicas.retain(local);
            resolved.assets = resolved.assets.filter(local);
        }
        resolved.replicas.retain(|r| r != &resolved.primary);
        resolved
    }
}

/// Stores built so far, by name, and full chains by what they resolve to
#[derive(Default)]
struct Built {
    config: Option<StorageConfig>,
    stores: HashMap<String, Arc<dyn EventStore>>,
    blobs: HashMap<String, Arc<dyn BlobStore>>,
    outboxes: HashMap<String, Arc<Outbox>>,
    mirrors: HashMap<Resolved, Arc<Mirror>>,
    chains: HashMap<Resolved, Arc<dyn EventStore>>,
    routes: Option<BTreeMap<String, String>>,
}

static BUILT: LazyLock<Mutex<Built>> = LazyLock::new(Default::default);

/// Forgets built stores (after the config changed)
pub fn reset() {
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    let routes = built.routes.take();
    *built = Built { routes, ..Default::default() };
}

/// Opens one named store as an event store (no outbox, no mirror)
pub fn open_store(name: &str, spec: &StoreSpec) -> Result<Arc<dyn EventStore>> {
    Ok(match spec.kind.as_str() {
        "files" => {
            if name == FILES {
                return Ok(Arc::new(SharedFiles));
            }
            Arc::new(JsonlStore::new(PathBuf::from(spec.url.as_deref().context("A second files store needs a folder as url")?)))
        }
        "sql" => Arc::new(Generic::new(SqlBackend::connect(spec.url.as_deref().unwrap_or_default(), spec.connect_timeout())?)),
        "document" => Arc::new(Generic::new(DocumentBackend::connect(spec.url.as_deref().unwrap_or_default(), spec.database.as_deref(), spec.connect_timeout())?)),
        "plugin" => Arc::new(Generic::new(PluginBackend::connect(spec.url.as_deref().unwrap_or_default(), spec.token.as_deref())?)),
        "objects" => anyhow::bail!("The object store '{name}' keeps blobs only"),
        other => anyhow::bail!("Unknown store kind '{other}'"),
    })
}

/// The shared files store (`JsonlStore::shared`) behind an `Arc`
struct SharedFiles;

macro_rules! forward {
    ($($name:ident ( $($arg:ident : $ty:ty),* ) -> $ret:ty;)*) => {
        $(fn $name(&self, $($arg: $ty),*) -> $ret { JsonlStore::shared().$name($($arg),*) })*
    };
}

impl EventStore for SharedFiles {
    forward! {
        put_record(kind: &str, id: &str, org: &str, body: &str) -> Result<()>;
        record(kind: &str, id: &str) -> Result<Option<String>>;
        records(kind: &str) -> Result<Vec<String>>;
        delete_record(kind: &str, id: &str) -> Result<()>;
        append(session: &str, events: Vec<crate::memory::NewEvent>) -> Result<Vec<crate::memory::Event>>;
        put_events(session: &str, events: Vec<crate::memory::Event>) -> Result<usize>;
        last_seq(session: &str) -> Result<u64>;
        sync(session: &str) -> Result<()>;
        read(session: &str) -> Result<crate::memory::ReadLog>;
        read_shared(session: &str) -> Result<Arc<crate::memory::ReadLog>>;
        read_page(session: &str, before_seq: Option<u64>, limit: usize) -> Result<crate::memory::Page>;
        put_blob(session: &str, bytes: &[u8]) -> Result<String>;
        get_blob(session: &str, reference: &str) -> Result<Vec<u8>>;
        delete_session(session: &str) -> Result<crate::memory::DeleteReport>;
        header(session: &str) -> Result<Option<crate::memory::SessionHeader>>;
        set_header(session: &str, change: crate::memory::HeaderChange) -> Result<crate::memory::SessionHeader>;
        put_header(header: &crate::memory::SessionHeader) -> Result<()>;
        list_sessions(filter: &crate::memory::SessionFilter) -> Result<Vec<crate::memory::SessionHeader>>;
    }
}

impl Built {
    fn config(&mut self) -> &StorageConfig {
        if self.config.is_none() {
            self.config = Some(StorageConfig::load().unwrap_or_else(|e| {
                tracing::warn!("⚠️ [Memory] {:#}; sessions use the files store", e);
                StorageConfig::default()
            }));
        }
        self.config.as_ref().unwrap()
    }

    fn named(&mut self, name: &str) -> Result<Arc<dyn EventStore>> {
        if let Some(store) = self.stores.get(name) {
            return Ok(store.clone());
        }
        let spec = self.config().spec(name).with_context(|| format!("No store named '{name}'"))?;
        let store: Arc<dyn EventStore> = if spec.kind == "files" || spec.kind == "objects" {
            open_store(name, &spec)?
        } else {
            // A remote database is connected on first use and again after a failure, so a database
            // that is down when the Engine starts gets an outbox like one that goes down later
            spec.validate()?;
            let (owned, down_for) = (name.to_string(), spec.down_for());
            Arc::new(super::lazy::Lazy::new(name, down_for, Box::new(move || open_store(&owned, &spec))))
        };
        self.stores.insert(name.to_string(), store.clone());
        Ok(store)
    }

    fn blob_store(&mut self, name: &str) -> Result<Arc<dyn BlobStore>> {
        if let Some(store) = self.blobs.get(name) {
            return Ok(store.clone());
        }
        let spec = self.config().spec(name).with_context(|| format!("No store named '{name}'"))?;
        let store: Arc<dyn BlobStore> = match spec.kind.as_str() {
            "objects" => Arc::new(ObjectBlobs::connect(spec.url.as_deref().unwrap_or_default(), &spec.options)?),
            _ => Arc::new(EventStoreBlobs(self.named(name)?)),
        };
        self.blobs.insert(name.to_string(), store.clone());
        Ok(store)
    }

    /// The primary as the chain uses it: behind an outbox when it is remote
    fn primary(&mut self, name: &str) -> Result<Arc<dyn EventStore>> {
        let store = self.named(name)?;
        let spec = self.config().spec(name).context("store")?;
        if spec.is_local() {
            return Ok(store);
        }
        Ok(self.queued(name, store, spec.down_for()))
    }

    fn queued(&mut self, name: &str, store: Arc<dyn EventStore>, down_for: std::time::Duration) -> Arc<Outbox> {
        if let Some(outbox) = self.outboxes.get(name) {
            return outbox.clone();
        }
        let outbox = Arc::new(Outbox::new(store, outbox_path(name)).with_down_for(down_for));
        self.outboxes.insert(name.to_string(), outbox.clone());
        outbox
    }

    fn chain(&mut self, resolved: &Resolved) -> Result<Arc<dyn EventStore>> {
        if let Some(store) = self.chains.get(resolved) {
            return Ok(store.clone());
        }
        let mut store = self.primary(&resolved.primary)?;
        if let Some(idle) = resolved.cache_idle_seconds {
            let raw = self.named(&resolved.primary)?;
            store = Arc::new(super::cache::Cached::new(store, raw, Arc::new(SharedFiles), idle));
        }
        if let Some(assets) = &resolved.assets {
            store = Arc::new(WithAssets { inner: store, blobs: self.blob_store(assets)? });
        }
        if !resolved.replicas.is_empty() {
            let mut replicas = Vec::new();
            for name in &resolved.replicas {
                replicas.push((name.clone(), self.named(name)?));
            }
            let mirror = Arc::new(Mirror::new(store, replicas));
            self.mirrors.insert(resolved.clone(), mirror.clone());
            store = mirror;
        }
        self.chains.insert(resolved.clone(), store.clone());
        Ok(store)
    }

    fn routes(&mut self) -> &mut BTreeMap<String, String> {
        if self.routes.is_none() {
            self.routes = Some(std::fs::read(routes_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        }
        self.routes.as_mut().unwrap()
    }
}

/// The session under which an event store keeps blobs it holds as an assets store
const ASSETS_CHAT: &str = "_assets";

/// An event store's own blobs used as an assets store
struct EventStoreBlobs(Arc<dyn EventStore>);

impl BlobStore for EventStoreBlobs {
    fn put(&self, _hex: &str, bytes: &[u8]) -> Result<()> {
        self.0.put_blob(ASSETS_CHAT, bytes).map(|_| ())
    }
    fn get(&self, hex: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.0.get_blob(ASSETS_CHAT, &format!("sha256:{hex}")).ok())
    }
}

/// The project a session belongs to, as recorded by `set_route`
pub fn route_of(session: &str) -> Option<String> {
    BUILT.lock().unwrap_or_else(|e| e.into_inner()).routes().get(session).cloned()
}

/// Records (or clears) the project of a session, so its project's rule applies
pub fn set_route(session: &str, project: Option<&str>) -> Result<()> {
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    let routes = built.routes();
    let changed = match project {
        Some(p) => routes.insert(session.to_string(), p.to_string()).as_deref() != Some(p),
        None => routes.remove(session).is_some(),
    };
    if changed {
        let bytes = serde_json::to_vec_pretty(&*routes)?;
        let path = routes_path();
        std::fs::create_dir_all(path.parent().context("memory folder")?)?;
        let temp = path.with_extension("json.part");
        std::fs::write(&temp, bytes)?;
        std::fs::rename(&temp, &path)?;
    }
    Ok(())
}

/// What a session resolves to now
pub fn resolve_session(session: &str) -> Resolved {
    let project = route_of(session);
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    built.config().resolve(session, project.as_deref())
}

/// The store chain of a session. When a store cannot be opened (a database is down at start), the
/// error is returned: callers log it and the session answer goes on without its log line.
pub fn chain_for(session: &str) -> Result<Arc<dyn EventStore>> {
    let resolved = resolve_session(session);
    if resolved.primary == FILES && resolved.replicas.is_empty() && resolved.assets.is_none() {
        return Ok(Arc::new(SharedFiles));
    }
    BUILT.lock().unwrap_or_else(|e| e.into_inner()).chain(&resolved)
}

/// The chain of a resolved rule (all sessions of the default rule, for listing)
pub fn chain_of(resolved: &Resolved) -> Result<Arc<dyn EventStore>> {
    if resolved.primary == FILES && resolved.replicas.is_empty() && resolved.assets.is_none() {
        return Ok(Arc::new(SharedFiles));
    }
    BUILT.lock().unwrap_or_else(|e| e.into_inner()).chain(resolved)
}

/// A named primary with its existing outbox; records share that queue and sender.
pub fn record_store(name: &str) -> Result<Arc<dyn EventStore>> {
    let mut built = BUILT.lock().unwrap_or_else(|error| error.into_inner());
    let spec = built.config().spec(name).context("record store")?;
    let store = built.named(name)?;
    if spec.kind == "files" { return Ok(store); }
    Ok(built.queued(name, store, spec.down_for()))
}

/// One named store, opened (for copies, tests and pulls)
pub fn named_store(name: &str) -> Result<Arc<dyn EventStore>> {
    BUILT.lock().unwrap_or_else(|e| e.into_inner()).named(name)
}

/// Every distinct chain the config can resolve to: the default, each project's and each session's
pub fn all_rules() -> Vec<Resolved> {
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    let config = built.config().clone();
    let mut rules = vec![config.resolve("", None)];
    for project in config.projects.keys() {
        rules.push(config.resolve("", Some(project)));
    }
    for session in config.sessions.keys() {
        rules.push(config.resolve(session, None));
    }
    rules.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    rules.dedup();
    rules
}

/// Sync state: each replica of each mirror, and each outbox
pub fn sync_status() -> (Vec<ReplicaStatus>, BTreeMap<String, OutboxStatus>) {
    let built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    let mut replicas: Vec<ReplicaStatus> = built.mirrors.values().flat_map(|m| m.status()).collect();
    replicas.sort_by(|a, b| a.name.cmp(&b.name));
    replicas.dedup_by(|a, b| a.name == b.name);
    let outboxes = built.outboxes.iter().map(|(name, o)| (name.clone(), o.status())).collect();
    (replicas, outboxes)
}

fn outbox_path(name: &str) -> std::path::PathBuf {
    crate::memory::memory_root().join("outbox").join(name)
}

/// Flushes this store before a primary switch, including writes queued before a restart.
pub fn flush_outbox(name: &str) -> Result<()> {
    let queue = {
        let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(outbox) = built.outboxes.get(name) {
            outbox.clone()
        } else {
            if !outbox_path(name).try_exists()? { return Ok(()); }
            let spec = built.config().spec(name).context("source outbox store")?;
            let store = built.named(name)?;
            built.queued(name, store, spec.down_for())
        }
    };
    queue.flush_for_switch()
}

/// Sends what is waiting now: every mirror and outbox
pub fn sync_now() {
    let (mirrors, outboxes): (Vec<Arc<Mirror>>, Vec<Arc<Outbox>>) = {
        let built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
        (built.mirrors.values().cloned().collect(), built.outboxes.values().cloned().collect())
    };
    for outbox in outboxes {
        let _ = outbox.flush();
    }
    for mirror in mirrors {
        mirror.sync_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> StorageConfig {
        serde_json::from_value(serde_json::json!({
            "stores": {
                "db": { "kind": "sql", "url": "sqlite:///tmp/x.db" },
                "pg": { "kind": "sql", "url": "postgres://u:secret@h/db" },
                "s3": { "kind": "objects", "url": "s3://b/p", "options": { "aws_secret_access_key": "k", "aws_region": "r" } }
            },
            "default": { "primary": "files", "replicas": ["pg"] },
            "projects": { "p1": { "primary": "db" } },
            "sessions": { "private": { "never_remote": true } }
        }))
        .unwrap()
    }

    #[test]
    fn test_nearest_rule_wins_and_never_remote_stays_local() {
        let config = config();
        config.check().unwrap();
        assert_eq!(config.resolve("c", None), Resolved { primary: "files".into(), replicas: vec!["pg".into()], assets: None, cache_idle_seconds: None });
        assert_eq!(config.resolve("c", Some("p1")), Resolved { primary: "db".into(), replicas: vec![], assets: None, cache_idle_seconds: None });
        assert_eq!(config.resolve("private", Some("p1")), Resolved { primary: "files".into(), replicas: vec![], assets: None, cache_idle_seconds: None });
        assert_eq!(StorageConfig::default().resolve("c", None).primary, "files");
    }

    #[test]
    fn test_timeouts_are_settings_with_defaults() {
        let spec: StoreSpec = serde_json::from_value(serde_json::json!({ "kind": "sql", "url": "postgres://h/db" })).unwrap();
        assert_eq!((spec.connect_timeout().as_secs(), spec.down_for().as_secs()), (3, 15));
        let spec: StoreSpec = serde_json::from_value(serde_json::json!({ "kind": "sql", "url": "postgres://h/db", "connect_timeout_seconds": 1, "down_for_seconds": 40 })).unwrap();
        assert_eq!((spec.connect_timeout().as_secs(), spec.down_for().as_secs()), (1, 40));
        spec.validate().unwrap();
        let zero: StoreSpec = serde_json::from_value(serde_json::json!({ "kind": "sql", "url": "postgres://h/db", "connect_timeout_seconds": 0 })).unwrap();
        assert!(zero.validate().is_err());
        assert_eq!(zero.connect_timeout().as_secs(), 3);
        assert!(serde_json::from_value::<StoreSpec>(serde_json::json!({ "kind": "sql", "connect_timeout_seconds": "fast" })).is_err());
    }

    #[test]
    fn test_bad_configs_are_refused_and_secrets_masked() {
        let mut bad = config();
        bad.default.primary = Some("missing".into());
        assert!(bad.check().is_err());
        let mut bad = config();
        bad.default.primary = Some("s3".into());
        assert!(bad.check().is_err());
        let config = config();
        let masked = config.stores["pg"].masked();
        assert!(!masked.url.unwrap().contains("secret"));
        let masked = config.stores["s3"].masked();
        assert_eq!(masked.options["aws_secret_access_key"], "****");
        assert_eq!(masked.options["aws_region"], "r");
        assert!(config.stores["db"].is_local() && !config.stores["pg"].is_local());
    }
}
