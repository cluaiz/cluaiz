//! Chat stores besides the built-in files (`JsonlStore`): SQL databases, document databases, store
//! plugins, object stores for blobs, and the layers that combine them (mirror, outbox, assets).
//!
//! Every database adapter implements the small `Backend` trait (insert events that already have
//! their seq, read a page, headers, blobs); `Generic` turns any `Backend` into a full `EventStore`
//! (seq numbers, client ids stored once, large fields to blobs). So a new kind of database is one
//! `Backend`, and the rest of the Engine never changes.

pub mod config;
pub mod document;
pub mod mirror;
pub mod objects;
pub mod outbox;
pub mod plugin;
pub mod sql;

use super::events::{valid_client_id, Event, NewEvent, EVENT_VERSION};
use super::store::{fresh_events, ChatFilter, ChatHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog, BLOB_BYTES};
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

/// String fields longer than `BLOB_BYTES` become blob references, stored with `put`
pub fn move_large_fields(event: &mut NewEvent, put: &dyn Fn(&[u8]) -> Result<String>) -> Result<()> {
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
/// follow the chat's last seq without a gap.
pub trait Backend: Send + Sync {
    fn last_seq(&self, chat: &str) -> Result<u64>;
    /// Which of these ids the chat already has
    fn known_ids(&self, chat: &str, ids: &[String]) -> Result<HashSet<String>>;
    fn insert(&self, chat: &str, events: &[Event]) -> Result<()>;
    /// Up to `limit` events with seq below `before` (all when `None`), oldest first
    fn page(&self, chat: &str, before: Option<u64>, limit: usize) -> Result<Page>;
    fn all(&self, chat: &str) -> Result<Vec<Event>>;
    fn get_header(&self, chat: &str) -> Result<Option<ChatHeader>>;
    fn put_header(&self, header: &ChatHeader) -> Result<()>;
    fn headers(&self) -> Result<Vec<ChatHeader>>;
    fn delete(&self, chat: &str) -> Result<DeleteReport>;
    fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()>;
    fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>>;
}

/// Any `Backend` as a full `EventStore`. One writer per chat at a time (a lock per chat).
pub struct Generic<B: Backend> {
    backend: B,
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl<B: Backend> Generic<B> {
    pub fn new(backend: B) -> Self {
        Self { backend, locks: Mutex::new(HashMap::new()) }
    }

    fn lock(&self, chat: &str) -> Arc<Mutex<()>> {
        self.locks.lock().unwrap_or_else(|e| e.into_inner()).entry(chat.to_string()).or_default().clone()
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn apply(mut header: ChatHeader, change: HeaderChange) -> ChatHeader {
    if let Some(title) = change.title {
        header.title = title;
    }
    if let Some(project) = change.project_id {
        header.project_id = project;
    }
    if let Some(app) = change.app {
        header.app = app;
    }
    header
}

impl<B: Backend> EventStore for Generic<B> {
    fn append(&self, chat: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        for new in &events {
            if let Some(id) = &new.id {
                anyhow::ensure!(valid_client_id(id), "An event id is 1 to 128 visible characters without spaces");
            }
        }
        let lock = self.lock(chat);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let given: Vec<String> = events.iter().filter_map(|e| e.id.clone()).collect();
        let known = if given.is_empty() { HashSet::new() } else { self.backend.known_ids(chat, &given)? };
        let next = self.backend.last_seq(chat)? + 1;
        let now = now_rfc3339();
        let mut ready: Vec<Event> = Vec::with_capacity(events.len());
        let mut batch = HashSet::new();
        for mut new in events {
            if let Some(id) = &new.id {
                if known.contains(id) || !batch.insert(id.clone()) {
                    continue;
                }
            }
            for reserved in ["v", "id", "chat", "seq", "ts", "kind"] {
                new.data.remove(reserved);
            }
            move_large_fields(&mut new, &|bytes| self.put_blob(chat, bytes))?;
            ready.push(Event {
                v: EVENT_VERSION,
                id: new.event_id(),
                chat: chat.to_string(),
                seq: next + ready.len() as u64,
                ts: new.ts.unwrap_or_else(|| now.clone()),
                kind: new.kind,
                data: new.data,
            });
        }
        if !ready.is_empty() {
            self.backend.insert(chat, &ready)?;
        }
        Ok(ready)
    }

    fn put_events(&self, chat: &str, events: Vec<Event>) -> Result<usize> {
        let lock = self.lock(chat);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = fresh_events(chat, self.backend.last_seq(chat)? + 1, events)?;
        if !fresh.is_empty() {
            self.backend.insert(chat, &fresh)?;
        }
        Ok(fresh.len())
    }

    fn last_seq(&self, chat: &str) -> Result<u64> {
        self.backend.last_seq(chat)
    }

    fn sync(&self, chat: &str) -> Result<()> {
        // Databases make each write durable when it commits; the header follows once per turn
        let last_seq = self.backend.last_seq(chat)?;
        if last_seq == 0 {
            return Ok(());
        }
        let mut header = self.backend.get_header(chat)?.unwrap_or_else(|| ChatHeader { id: chat.to_string(), created: now_rfc3339(), ..Default::default() });
        if last_seq > header.last_seq {
            header.last_seq = last_seq;
            header.updated = now_rfc3339();
            self.backend.put_header(&header)?;
        }
        Ok(())
    }

    fn read(&self, chat: &str) -> Result<ReadLog> {
        Ok(ReadLog { events: self.backend.all(chat)?, skipped_lines: 0 })
    }

    fn read_page(&self, chat: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.backend.page(chat, before_seq, limit)
    }

    fn put_blob(&self, _chat: &str, bytes: &[u8]) -> Result<String> {
        let (reference, hex) = blob_reference(bytes);
        self.backend.put_blob(&hex, bytes)?;
        Ok(reference)
    }

    fn get_blob(&self, _chat: &str, reference: &str) -> Result<Vec<u8>> {
        self.backend.get_blob(blob_hex(reference)?)?.context("no such blob")
    }

    fn delete_chat(&self, chat: &str) -> Result<DeleteReport> {
        let lock = self.lock(chat);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.backend.delete(chat)
    }

    fn header(&self, chat: &str) -> Result<Option<ChatHeader>> {
        self.backend.get_header(chat)
    }

    fn set_header(&self, chat: &str, change: HeaderChange) -> Result<ChatHeader> {
        let lock = self.lock(chat);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_rfc3339();
        let header = self.backend.get_header(chat)?.unwrap_or_else(|| ChatHeader { id: chat.to_string(), created: now.clone(), ..Default::default() });
        let mut header = apply(header, change);
        header.last_seq = header.last_seq.max(self.backend.last_seq(chat)?);
        header.updated = now;
        self.backend.put_header(&header)?;
        Ok(header)
    }

    fn put_header(&self, header: &ChatHeader) -> Result<()> {
        self.backend.put_header(header)
    }

    fn list_chats(&self, filter: &ChatFilter) -> Result<Vec<ChatHeader>> {
        let mut chats: Vec<ChatHeader> =
            self.backend.headers()?.into_iter().filter(|h| filter.project_id.is_none() || h.project_id == filter.project_id).collect();
        chats.sort_by(|a, b| b.updated.cmp(&a.updated));
        Ok(chats)
    }
}

/// A store whose blobs go to their own store (an assets rule): large fields are moved there before
/// the events reach the inner store, and blob reads look there first
pub struct WithAssets {
    pub inner: Arc<dyn EventStore>,
    pub blobs: Arc<dyn BlobStore>,
}

impl EventStore for WithAssets {
    fn append(&self, chat: &str, mut events: Vec<NewEvent>) -> Result<Vec<Event>> {
        for event in &mut events {
            move_large_fields(event, &|bytes| self.put_blob(chat, bytes))?;
        }
        self.inner.append(chat, events)
    }
    fn put_events(&self, chat: &str, events: Vec<Event>) -> Result<usize> {
        self.inner.put_events(chat, events)
    }
    fn last_seq(&self, chat: &str) -> Result<u64> {
        self.inner.last_seq(chat)
    }
    fn sync(&self, chat: &str) -> Result<()> {
        self.inner.sync(chat)
    }
    fn read(&self, chat: &str) -> Result<ReadLog> {
        self.inner.read(chat)
    }
    fn read_shared(&self, chat: &str) -> Result<Arc<ReadLog>> {
        self.inner.read_shared(chat)
    }
    fn read_page(&self, chat: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.inner.read_page(chat, before_seq, limit)
    }
    fn put_blob(&self, _chat: &str, bytes: &[u8]) -> Result<String> {
        let (reference, hex) = blob_reference(bytes);
        self.blobs.put(&hex, bytes)?;
        Ok(reference)
    }
    fn get_blob(&self, chat: &str, reference: &str) -> Result<Vec<u8>> {
        match self.blobs.get(blob_hex(reference)?)? {
            Some(bytes) => Ok(bytes),
            None => self.inner.get_blob(chat, reference),
        }
    }
    fn delete_chat(&self, chat: &str) -> Result<DeleteReport> {
        self.inner.delete_chat(chat)
    }
    fn header(&self, chat: &str) -> Result<Option<ChatHeader>> {
        self.inner.header(chat)
    }
    fn set_header(&self, chat: &str, change: HeaderChange) -> Result<ChatHeader> {
        self.inner.set_header(chat, change)
    }
    fn put_header(&self, header: &ChatHeader) -> Result<()> {
        self.inner.put_header(header)
    }
    fn list_chats(&self, filter: &ChatFilter) -> Result<Vec<ChatHeader>> {
        self.inner.list_chats(filter)
    }
}

/// Copies one chat from one store to another: events after the target's last seq, the blobs they
/// reference, and the header. Returns how many events were added.
pub fn copy_chat(from: &dyn EventStore, to: &dyn EventStore, chat: &str) -> Result<usize> {
    let have = to.last_seq(chat)?;
    let events: Vec<Event> = from.read(chat)?.events.into_iter().filter(|e| e.seq > have).collect();
    for event in &events {
        for reference in blob_refs(event) {
            if to.get_blob(chat, &reference).is_err() {
                let bytes = from.get_blob(chat, &reference)?;
                to.put_blob(chat, &bytes)?;
            }
        }
    }
    let added = to.put_events(chat, events)?;
    if let Some(header) = from.header(chat)? {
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
        headers: Mutex<HashMap<String, ChatHeader>>,
        blobs: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl Backend for RamBackend {
        fn last_seq(&self, chat: &str) -> Result<u64> {
            Ok(self.events.lock().unwrap().get(chat).and_then(|l| l.last()).map_or(0, |e| e.seq))
        }
        fn known_ids(&self, chat: &str, ids: &[String]) -> Result<HashSet<String>> {
            let events = self.events.lock().unwrap();
            Ok(events.get(chat).into_iter().flatten().filter(|e| ids.contains(&e.id)).map(|e| e.id.clone()).collect())
        }
        fn insert(&self, chat: &str, events: &[Event]) -> Result<()> {
            self.events.lock().unwrap().entry(chat.to_string()).or_default().extend(events.iter().cloned());
            Ok(())
        }
        fn page(&self, chat: &str, before: Option<u64>, limit: usize) -> Result<Page> {
            let events = self.all(chat)?;
            let end = before.map_or(events.len(), |b| events.partition_point(|e| e.seq < b));
            let start = end.saturating_sub(limit);
            Ok(Page { events: events[start..end].to_vec(), more: start > 0 })
        }
        fn all(&self, chat: &str) -> Result<Vec<Event>> {
            Ok(self.events.lock().unwrap().get(chat).cloned().unwrap_or_default())
        }
        fn get_header(&self, chat: &str) -> Result<Option<ChatHeader>> {
            Ok(self.headers.lock().unwrap().get(chat).cloned())
        }
        fn put_header(&self, header: &ChatHeader) -> Result<()> {
            self.headers.lock().unwrap().insert(header.id.clone(), header.clone());
            Ok(())
        }
        fn headers(&self) -> Result<Vec<ChatHeader>> {
            Ok(self.headers.lock().unwrap().values().cloned().collect())
        }
        fn delete(&self, chat: &str) -> Result<DeleteReport> {
            self.headers.lock().unwrap().remove(chat);
            let removed = self.events.lock().unwrap().remove(chat).map_or(0, |l| l.len());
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

    #[test]
    fn test_generic_store_conformance() {
        crate::memory::store::tests::conformance(&Generic::new(RamBackend::default()));
    }

    #[test]
    fn test_copy_chat_moves_events_blobs_and_header() {
        let from = Generic::new(RamBackend::default());
        let to = Generic::new(RamBackend::default());
        let big = "z".repeat(BLOB_BYTES + 10);
        from.append("c", vec![NewEvent::new("tool_result", serde_json::json!({ "result": big }))]).unwrap();
        from.set_header("c", HeaderChange { title: Some(Some("T".into())), ..Default::default() }).unwrap();
        assert_eq!(copy_chat(&from, &to, "c").unwrap(), 1);
        assert_eq!(copy_chat(&from, &to, "c").unwrap(), 0);
        let event = &to.read("c").unwrap().events[0];
        let reference = event.data["result"]["blob"].as_str().unwrap();
        assert_eq!(to.get_blob("c", reference).unwrap(), big.as_bytes());
        assert_eq!(to.header("c").unwrap().unwrap().title.as_deref(), Some("T"));
    }
}
