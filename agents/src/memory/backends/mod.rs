//! Session stores besides the built-in files (`JsonlStore`): SQL databases, document databases, store
//! plugins, object stores for blobs, and the layers that combine them (mirror, outbox, assets).
//!
//! Every database adapter implements the small `Backend` trait (insert events that already have
//! their seq, read a page, headers, blobs); `Generic` turns any `Backend` into a full `EventStore`
//! (seq numbers, client ids stored once, large fields to blobs). So a new kind of database is one
//! `Backend`, and the rest of the Engine never changes.

pub mod cache;
pub mod config;
pub mod copy_records;
pub mod document;
pub mod lazy;
pub mod mirror;
pub mod objects;
pub mod outbox;
pub mod plugin;
pub mod records;
pub mod sql;

use super::embeddings::{Hit, VectorQuery};
use super::events::{valid_client_id, Event, NewEvent, EVENT_VERSION};
use super::store::{fresh_events, SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog, BLOB_BYTES};
use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, LazyLock, Mutex};

/// The runtime that runs database calls. `EventStore` is synchronous; the database drivers are
/// async. A call is sent to this runtime and the caller waits for the answer, so it works the same
/// from a plain thread and from inside the Engine's own runtime.
static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("cluaiz-store")
        .enable_all()
        .build()
        .expect("store runtime")
});

/// Runs a database call on the store runtime and waits for it
pub fn block<F, T>(future: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    RUNTIME.spawn(async move {
        let _ = tx.send(future.await);
    });
    rx.recv().expect("store runtime stopped")
}

/// Hex sha256 of a blob reference (`sha256:<hex>`)
pub fn blob_hex(reference: &str) -> Result<&str> {
    let hex = reference.strip_prefix("sha256:").context("not a blob reference")?;
    anyhow::ensure!(hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()), "not a blob reference");
    Ok(hex)
}

pub fn blob_reference(bytes: &[u8]) -> (String, String) {
    let hex = format!("{:x}", Sha256::digest(bytes));
    (format!("sha256:{hex}"), hex)
}

/// Blob references an event carries (`{"blob": "sha256:…", "size": n}` fields)
pub fn blob_refs(event: &Event) -> Vec<String> {
    event.data.values().filter_map(|v| v.get("blob").and_then(Value::as_str)).filter(|r| blob_hex(r).is_ok()).map(str::to_string).collect()
}

/// String fields longer than `BLOB_BYTES` become blob references, stored with `put`. Vectors
/// (`embedding` events) stay in the event: every search reads them, and a blob read per vector
/// would make search wait on the blob store.
pub fn move_large_fields(event: &mut NewEvent, put: &dyn Fn(&[u8]) -> Result<String>) -> Result<()> {
    if event.kind == crate::memory::embeddings::KIND {
        return Ok(());
    }
    for value in event.data.values_mut() {
        if let Value::String(text) = value {
            if text.len() > BLOB_BYTES {
                let reference = put(text.as_bytes())?;
                *value = serde_json::json!({ "blob": reference, "size": text.len() });
            }
        }
    }
    Ok(())
}

/// Where blobs are kept when they have their own store (an assets rule)
pub trait BlobStore: Send + Sync {
    fn put(&self, hex: &str, bytes: &[u8]) -> Result<()>;
    fn get(&self, hex: &str) -> Result<Option<Vec<u8>>>;
}

/// What a database adapter provides. Events given to `insert` already have their id and seq, and
/// follow the session's last seq without a gap.
pub trait Backend: Send + Sync {
    /// Optional database-atomic allocation, deduplication and insertion of prepared events.
    fn append_atomic(&self, _session: &str, _events: &[Event]) -> Result<Option<Vec<Event>>> { Ok(None) }
    fn last_seq(&self, session: &str) -> Result<u64>;
    /// Which of these ids the session already has
    fn known_ids(&self, session: &str, ids: &[String]) -> Result<HashSet<String>>;
    fn insert(&self, session: &str, events: &[Event]) -> Result<()>;
    /// Up to `limit` events with seq below `before` (all when `None`), oldest first
    fn page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page>;
    fn all(&self, session: &str) -> Result<Vec<Event>>;
    fn get_header(&self, session: &str) -> Result<Option<SessionHeader>>;
    fn put_header(&self, header: &SessionHeader) -> Result<()>;
    fn headers(&self) -> Result<Vec<SessionHeader>>;
    fn delete(&self, session: &str) -> Result<DeleteReport>;
    fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()>;
    fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>>;
    /// Writes (or replaces) one record kept beside the sessions: a user, an organisation or an
    /// activity line (`kind`), its id, the organisation it belongs to, and its JSON
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()>;
    /// The JSON of every record of a kind
    fn records(&self, kind: &str) -> Result<Vec<String>>;
    /// One record body, or None when (kind, id) is absent.
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>>;
    /// Deletes only (kind, id); deleting an absent record succeeds.
    fn delete_record(&self, kind: &str, id: &str) -> Result<()>;
    /// Searches vectors inside the store when it can (pgvector, a plugin); None: the Engine searches
    /// (`embeddings::search`). Asked only when `embeddings.search.backend_native` is on.
    fn vector_search(&self, _query: &VectorQuery) -> Result<Option<Vec<Hit>>> {
        Ok(None)
    }
}

/// Times an append is numbered again when another process took its seq first (two Engines on one
/// database); past that the append fails and the caller (the outbox) tries later
const SEQ_RETRIES: usize = 8;

/// A refused insert because the key, (session, seq) or a record's, is taken (SQLite, Postgres, MySQL wording)
fn is_seq_conflict(e: &anyhow::Error) -> bool {
    let text = format!("{e:#}");
    ["UNIQUE constraint", "duplicate key", "Duplicate entry", "E11000"].iter().any(|m| text.contains(m))
}

fn append_backoff(attempt: usize) {
    let base = 5 * attempt as u64;
    let jitter = (uuid::Uuid::new_v4().as_u128() % u128::from(base + 1)) as u64;
    std::thread::sleep(std::time::Duration::from_millis(base + jitter));
}

/// Shared by optimistic stores and transaction-locked SQL append.
fn numbered(events: &[Event], first: u64, known: &HashSet<String>) -> Result<Vec<Event>> {
    let mut ready = Vec::new();
    for event in events.iter().filter(|event| !known.contains(&event.id)) {
        let mut event = event.clone();
        event.seq = first.checked_add(ready.len() as u64).context("Event sequence exhausted")?;
        ready.push(event);
    }
    Ok(ready)
}

/// Any `Backend` as a full `EventStore`. One writer per session at a time (a lock per session).
pub struct Generic<B: Backend> {
    backend: B,
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl<B: Backend> Generic<B> {
    pub fn new(backend: B) -> Self {
        Self { backend, locks: Mutex::new(HashMap::new()) }
    }

    fn lock(&self, session: &str) -> Arc<Mutex<()>> {
        self.locks.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn apply(mut header: SessionHeader, change: HeaderChange) -> SessionHeader {
    change.apply(&mut header);
    header
}

impl<B: Backend> EventStore for Generic<B> {
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
        let mut attempt = 0;
        loop {
            match self.backend.put_record(kind, id, org, body) {
                // Another Engine on this database wrote the same record at the same moment
                Err(error) if attempt < SEQ_RETRIES && is_seq_conflict(&error) => { attempt += 1; append_backoff(attempt); }
                result => return result,
            }
        }
    }
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> { self.backend.record(kind, id) }
    fn records(&self, kind: &str) -> Result<Vec<String>> { self.backend.records(kind) }
    fn delete_record(&self, kind: &str, id: &str) -> Result<()> { self.backend.delete_record(kind, id) }

    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        for new in &events {
            if let Some(id) = &new.id {
                anyhow::ensure!(valid_client_id(id), "An event id is 1 to 128 visible characters without spaces");
            }
        }
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let given: Vec<String> = events.iter().filter_map(|e| e.id.clone()).collect();
        let mut events = events;
        for new in &mut events {
            for reserved in ["v", "id", "session", "seq", "ts", "kind"] {
                new.data.remove(reserved);
            }
            move_large_fields(new, &|bytes| self.put_blob(session, bytes))?;
        }
        let now = now_rfc3339();
        let mut batch = HashSet::new();
        let prepared: Vec<Event> = events.iter().filter_map(|new| {
            let id = new.event_id();
            batch.insert(id.clone()).then(|| Event { v: EVENT_VERSION, id, session: session.into(), seq: 0, ts: new.ts.clone().unwrap_or_else(|| now.clone()), kind: new.kind.clone(), data: new.data.clone() })
        }).collect();
        // Two Engines on one database: the lock above is per process, so another Engine may take the
        // next seq first. The (session, seq) key refuses the second insert; the events are numbered
        // again after the other writer's and inserted again.
        let mut attempt = 0;
        loop {
            match self.backend.append_atomic(session, &prepared) {
                Ok(Some(ready)) => return Ok(ready),
                Ok(None) => {},
                Err(error) => {
                    let text = format!("{error:#}").to_ascii_lowercase();
                    if attempt + 1 >= SEQ_RETRIES || !(is_seq_conflict(&error) || ["database is locked", "database is busy", "deadlock", "could not serialize"].iter().any(|message| text.contains(message))) { return Err(error); }
                    attempt += 1;
                    append_backoff(attempt);
                    continue;
                }
            }
            let known = if given.is_empty() { HashSet::new() } else { self.backend.known_ids(session, &given)? };
            let next = self.backend.last_seq(session)? + 1;
            let ready = numbered(&prepared, next, &known)?;
            if ready.is_empty() {
                return Ok(ready);
            }
            match self.backend.insert(session, &ready) {
                Ok(()) => return Ok(ready),
                Err(e) if attempt + 1 < SEQ_RETRIES && (is_seq_conflict(&e) || self.backend.last_seq(session).is_ok_and(|last| last >= next)) => {
                    attempt += 1;
                    tracing::debug!("🔁 [Store] Session {} got seq {} from another writer; numbering again ({:#})", session, next, e);
                    // The other writer may still be committing: wait a little longer each time
                    append_backoff(attempt);
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = fresh_events(session, self.backend.last_seq(session)? + 1, events)?;
        if !fresh.is_empty() {
            self.backend.insert(session, &fresh)?;
        }
        Ok(fresh.len())
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        self.backend.last_seq(session)
    }

    fn sync(&self, session: &str) -> Result<()> {
        // Databases make each write durable when it commits; the header follows once per turn.
        // Under the session's lock, as `set_header`: a header read before a `set_header` and
        // written after it would undo the change (a title or project lost)
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let last_seq = self.backend.last_seq(session)?;
        if last_seq == 0 {
            return Ok(());
        }
        let mut header = match self.backend.get_header(session) {
            Ok(header) => header.unwrap_or_else(|| SessionHeader { id: session.to_string(), created: now_rfc3339(), ..Default::default() }),
            // The events are stored; a header that cannot be read stays as it is
            Err(error) if crate::memory::unreadable::is(&error) => return Ok(()),
            Err(error) => return Err(error),
        };
        if last_seq > header.last_seq {
            header.last_seq = last_seq;
            header.updated = now_rfc3339();
            self.backend.put_header(&header)?;
        }
        Ok(())
    }

    fn vector_search(&self, query: &VectorQuery) -> Result<Option<Vec<Hit>>> {
        self.backend.vector_search(query)
    }
    fn read(&self, session: &str) -> Result<ReadLog> {
        Ok(ReadLog { events: self.backend.all(session)?, skipped_lines: 0 })
    }

    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.backend.page(session, before_seq, limit)
    }

    fn put_blob(&self, _chat: &str, bytes: &[u8]) -> Result<String> {
        let (reference, hex) = blob_reference(bytes);
        self.backend.put_blob(&hex, bytes)?;
        Ok(reference)
    }

    fn get_blob(&self, _chat: &str, reference: &str) -> Result<Vec<u8>> {
        self.backend.get_blob(blob_hex(reference)?)?.context("no such blob")
    }

    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.backend.delete(session)
    }

    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        self.backend.get_header(session)
    }

    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_rfc3339();
        let header = self.backend.get_header(session)?.unwrap_or_else(|| SessionHeader { id: session.to_string(), created: now.clone(), ..Default::default() });
        let mut header = apply(header, change);
        header.last_seq = header.last_seq.max(self.backend.last_seq(session)?);
        header.updated = now;
        self.backend.put_header(&header)?;
        Ok(header)
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.backend.put_header(header)
    }

    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        let mut sessions: Vec<SessionHeader> =
            self.backend.headers()?.into_iter().filter(|h| filter.matches(h)).collect();
        sessions.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(sessions)
    }
}

/// A store whose blobs go to their own store (an assets rule): large fields are moved there before
/// the events reach the inner store, and blob reads look there first
pub struct WithAssets {
    pub inner: Arc<dyn EventStore>,
    pub blobs: Arc<dyn BlobStore>,
}

impl EventStore for WithAssets {
    fn append(&self, session: &str, mut events: Vec<NewEvent>) -> Result<Vec<Event>> {
        for event in &mut events {
            move_large_fields(event, &|bytes| self.put_blob(session, bytes))?;
        }
        self.inner.append(session, events)
    }
    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        self.inner.put_events(session, events)
    }
    fn last_seq(&self, session: &str) -> Result<u64> {
        self.inner.last_seq(session)
    }
    fn sync(&self, session: &str) -> Result<()> {
        self.inner.sync(session)
    }
    fn vector_search(&self, query: &VectorQuery) -> Result<Option<Vec<Hit>>> {
        self.inner.vector_search(query)
    }
    fn read(&self, session: &str) -> Result<ReadLog> {
        self.inner.read(session)
    }
    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        self.inner.read_shared(session)
    }
    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.inner.read_page(session, before_seq, limit)
    }
    fn put_blob(&self, _chat: &str, bytes: &[u8]) -> Result<String> {
        let (reference, hex) = blob_reference(bytes);
        self.blobs.put(&hex, bytes)?;
        Ok(reference)
    }
    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        match self.blobs.get(blob_hex(reference)?)? {
            Some(bytes) => Ok(bytes),
            None => self.inner.get_blob(session, reference),
        }
    }
    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        self.inner.delete_session(session)
    }
    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        self.inner.header(session)
    }
    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        self.inner.set_header(session, change)
    }
    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.inner.put_header(header)
    }
    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        self.inner.list_sessions(filter)
    }
}

/// Copies one session from one store to another: events after the target's last seq, the blobs they
/// reference, and the header. Returns how many events were added.
pub fn copy_session(from: &dyn EventStore, to: &dyn EventStore, session: &str) -> Result<usize> {
    let have = to.last_seq(session)?;
    let events: Vec<Event> = from.read(session)?.events.into_iter().filter(|e| e.seq > have).collect();
    for event in &events {
        for reference in blob_refs(event) {
            if to.get_blob(session, &reference).is_err() {
                let bytes = from.get_blob(session, &reference)?;
                to.put_blob(session, &bytes)?;
            }
        }
    }
    let added = to.put_events(session, events)?;
    if let Some(header) = from.header(session)? {
        to.put_header(&header)?;
    }
    Ok(added)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A `Backend` in RAM, to test `Generic` without a database
    #[derive(Default)]
    pub struct RamBackend {
        events: Mutex<HashMap<String, Vec<Event>>>,
        headers: Mutex<HashMap<String, SessionHeader>>,
        blobs: Mutex<HashMap<String, Vec<u8>>>,
        records: Mutex<std::collections::BTreeMap<(String, String), String>>,
    }

    impl Backend for RamBackend {
        fn put_record(&self, kind: &str, id: &str, _org: &str, body: &str) -> Result<()> {
            self.records.lock().unwrap().insert((kind.to_string(), id.to_string()), body.to_string());
            Ok(())
        }
        fn records(&self, kind: &str) -> Result<Vec<String>> {
            Ok(self.records.lock().unwrap().iter().filter(|((k, _), _)| k == kind).map(|(_, v)| v.clone()).collect())
        }
        fn record(&self, kind: &str, id: &str) -> Result<Option<String>> {
            Ok(self.records.lock().unwrap_or_else(|e| e.into_inner()).get(&(kind.into(), id.into())).cloned())
        }
        fn delete_record(&self, kind: &str, id: &str) -> Result<()> {
            self.records.lock().unwrap_or_else(|e| e.into_inner()).remove(&(kind.into(), id.into()));
            Ok(())
        }
        fn last_seq(&self, session: &str) -> Result<u64> {
            Ok(self.events.lock().unwrap().get(session).and_then(|l| l.last()).map_or(0, |e| e.seq))
        }
        fn known_ids(&self, session: &str, ids: &[String]) -> Result<HashSet<String>> {
            let events = self.events.lock().unwrap();
            Ok(events.get(session).into_iter().flatten().filter(|e| ids.contains(&e.id)).map(|e| e.id.clone()).collect())
        }
        fn insert(&self, session: &str, events: &[Event]) -> Result<()> {
            self.events.lock().unwrap().entry(session.to_string()).or_default().extend(events.iter().cloned());
            Ok(())
        }
        fn page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
            let events = self.all(session)?;
            let end = before.map_or(events.len(), |b| events.partition_point(|e| e.seq < b));
            let start = end.saturating_sub(limit);
            Ok(Page { events: events[start..end].to_vec(), more: start > 0 })
        }
        fn all(&self, session: &str) -> Result<Vec<Event>> {
            Ok(self.events.lock().unwrap().get(session).cloned().unwrap_or_default())
        }
        fn get_header(&self, session: &str) -> Result<Option<SessionHeader>> {
            Ok(self.headers.lock().unwrap().get(session).cloned())
        }
        fn put_header(&self, header: &SessionHeader) -> Result<()> {
            self.headers.lock().unwrap().insert(header.id.clone(), header.clone());
            Ok(())
        }
        fn headers(&self) -> Result<Vec<SessionHeader>> {
            Ok(self.headers.lock().unwrap().values().cloned().collect())
        }
        fn delete(&self, session: &str) -> Result<DeleteReport> {
            self.headers.lock().unwrap().remove(session);
            let removed = self.events.lock().unwrap().remove(session).map_or(0, |l| l.len());
            Ok(DeleteReport { files: removed.min(1), bytes: removed as u64 })
        }
        fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()> {
            self.blobs.lock().unwrap().insert(hex.to_string(), bytes.to_vec());
            Ok(())
        }
        fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.blobs.lock().unwrap().get(hex).cloned())
        }
    }

    pub fn record_conformance(backend: &dyn Backend) -> Result<()> {
        let id = format!("record-{}", uuid::Uuid::new_v4().simple());
        assert_eq!(backend.record("note", &id)?, None);
        backend.delete_record("note", &id)?;
        backend.put_record("note", &id, "org-a", "first ☂")?;
        backend.put_record("agent", &id, "org-a", "other kind")?;
        assert_eq!(backend.record("note", &id)?.as_deref(), Some("first ☂"));
        backend.put_record("note", &id, "org-a", "edited")?;
        assert_eq!(backend.record("note", &id)?.as_deref(), Some("edited"));
        assert_eq!(backend.records("note")?.iter().filter(|v| *v == "edited").count(), 1);
        backend.delete_record("note", &id)?;
        assert_eq!(backend.record("note", &id)?, None);
        assert!(!backend.records("note")?.contains(&"edited".to_string()));
        assert_eq!(backend.record("agent", &id)?.as_deref(), Some("other kind"));
        backend.delete_record("agent", &id)?;
        backend.delete_record("note", &id)?;
        let quoted = "id' OR 1=1 --";
        backend.put_record("note", quoted, "org-a", "literal")?;
        assert_eq!(backend.record("note", quoted)?.as_deref(), Some("literal"));
        backend.delete_record("note", quoted)?;
        Ok(())
    }

    #[test]
    fn test_record_event_store_bridge() -> Result<()> {
        let direct: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let connected = direct.clone();
        let lazy: Arc<dyn EventStore> = Arc::new(crate::memory::backends::lazy::Lazy::new("records", std::time::Duration::ZERO, Box::new(move || Ok(connected.clone()))));
        for store in [direct, lazy] {
            assert_eq!(store.record("note", "n")?, None);
            store.put_record("note", "n", "org", "body")?;
            assert_eq!(store.record("note", "n")?.as_deref(), Some("body"));
            assert_eq!(store.records("note")?, vec!["body"]);
            store.delete_record("note", "n")?;
            assert_eq!(store.record("note", "n")?, None);
        }
        Ok(())
    }

    #[test]
    fn test_record_crud_ram() -> Result<()> {
        record_conformance(&RamBackend::default())
    }

    #[test]
    fn test_generic_store_conformance() {
        crate::memory::store::tests::conformance(&Generic::new(RamBackend::default()));
    }

    #[test]
    fn test_copy_session_moves_events_blobs_and_header() {
        let from = Generic::new(RamBackend::default());
        let to = Generic::new(RamBackend::default());
        let big = "z".repeat(BLOB_BYTES + 10);
        from.append("c", vec![NewEvent::new("tool_result", serde_json::json!({ "result": big }))]).unwrap();
        from.set_header("c", HeaderChange { title: Some(Some("T".into())), ..Default::default() }).unwrap();
        assert_eq!(copy_session(&from, &to, "c").unwrap(), 1);
        assert_eq!(copy_session(&from, &to, "c").unwrap(), 0);
        let event = &to.read("c").unwrap().events[0];
        let reference = event.data["result"]["blob"].as_str().unwrap();
        assert_eq!(to.get_blob("c", reference).unwrap(), big.as_bytes());
        assert_eq!(to.header("c").unwrap().unwrap().title.as_deref(), Some("T"));
    }
}
