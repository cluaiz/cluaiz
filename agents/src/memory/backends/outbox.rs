//! The outbox in front of a remote primary (a database on another machine, a plugin): a message is
//! first written to a small local queue and sent from there, so a network drop never blocks or
//! loses a message. The queue empties once the remote store has the events.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/outbox/<store>/<chat>/pending.jsonl   events not sent yet (full events)
//! <CLUAIZ_HOME>/memory/outbox/<store>/<chat>/seq              the chat's last seq known here
//! <CLUAIZ_HOME>/memory/outbox/<store>/blobs/<sha256>          blobs not sent yet
//! ```
//!
//! This Engine is the chat's only writer, so it numbers new events itself from the last seq it
//! knows (the remote store's, or the queue's). A chat never written here while the remote store is
//! down has no known seq: that append fails with a clear error instead of guessing.

use super::{blob_hex, blob_reference, blob_refs, move_large_fields};
use crate::memory::events::{valid_client_id, Event, NewEvent, EVENT_VERSION};
use crate::memory::store::{ChatFilter, ChatHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

/// How often the sender retries while the remote store is down
const RETRY: Duration = Duration::from_secs(5);
/// After a failed call, reads answer "unavailable" at once for this long instead of waiting for
/// the network again; the sender keeps trying in the background
const DOWN_FOR: Duration = Duration::from_secs(15);

struct Shared {
    remote: Arc<dyn EventStore>,
    dir: PathBuf,
    /// Per chat: last seq known here and the client ids of queued events
    chats: Mutex<HashMap<String, Arc<Mutex<Option<(u64, HashSet<String>)>>>>>,
    wake: (Mutex<bool>, Condvar),
    last_error: Mutex<Option<String>>,
    last_sent: Mutex<Option<String>>,
    down_until: Mutex<Option<std::time::Instant>>,
}

pub struct Outbox {
    shared: Arc<Shared>,
}

/// What the outbox holds now
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct OutboxStatus {
    pub queued_events: usize,
    pub queued_chats: usize,
    pub last_sent: Option<String>,
    pub last_error: Option<String>,
}

impl Outbox {
    pub fn new(remote: Arc<dyn EventStore>, dir: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            remote,
            dir,
            chats: Mutex::new(HashMap::new()),
            wake: (Mutex::new(true), Condvar::new()),
            last_error: Mutex::new(None),
            last_sent: Mutex::new(None),
            down_until: Mutex::new(None),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new().name("cluaiz-outbox".into()).spawn(move || sender(weak)).expect("outbox thread");
        Self { shared }
    }

    pub fn status(&self) -> OutboxStatus {
        let mut status = OutboxStatus { last_sent: self.shared.last_sent.lock().unwrap().clone(), last_error: self.shared.last_error.lock().unwrap().clone(), ..Default::default() };
        for chat in self.shared.queued_chats() {
            let count = self.shared.pending(&chat).map_or(0, |p| p.len());
            if count > 0 {
                status.queued_chats += 1;
                status.queued_events += count;
            }
        }
        status
    }

    /// Sends what is queued now, waiting for the answer (tests, and before a primary switch)
    pub fn flush(&self) -> Result<()> {
        self.shared.send_all()
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Shared {
    /// A call to the remote store, unless it failed a moment ago (then at once an error)
    fn remote<T>(&self, call: impl FnOnce(&dyn EventStore) -> Result<T>) -> Result<T> {
        if self.down_until.lock().unwrap().is_some_and(|until| std::time::Instant::now() < until) {
            anyhow::bail!("The remote chat store is not reachable now; new messages wait in the outbox");
        }
        let result = call(&*self.remote);
        if result.is_err() {
            *self.down_until.lock().unwrap() = Some(std::time::Instant::now() + DOWN_FOR);
        }
        result
    }

    fn chat_dir(&self, chat: &str) -> PathBuf {
        self.dir.join(crate::memory::chat_stem(chat))
    }

    fn lock(&self, chat: &str) -> Arc<Mutex<Option<(u64, HashSet<String>)>>> {
        self.chats.lock().unwrap_or_else(|e| e.into_inner()).entry(chat.to_string()).or_default().clone()
    }

    fn pending(&self, chat: &str) -> Result<Vec<Event>> {
        let path = self.chat_dir(chat).join("pending.jsonl");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        // A line cut by a crash is dropped: it was never acknowledged to the caller
        Ok(text.lines().filter_map(|l| serde_json::from_str::<Event>(l).ok()).collect())
    }

    fn write_pending(&self, chat: &str, events: &[Event]) -> Result<()> {
        let dir = self.chat_dir(chat);
        std::fs::create_dir_all(&dir)?;
        let temp = dir.join("pending.jsonl.part");
        let mut buffer = Vec::new();
        for event in events {
            serde_json::to_writer(&mut buffer, event)?;
            buffer.push(b'\n');
        }
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&buffer)?;
        file.sync_all()?;
        std::fs::rename(&temp, dir.join("pending.jsonl"))?;
        Ok(())
    }

    fn queued_chats(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("pending.jsonl").is_file())
            .filter_map(|e| std::fs::read_to_string(e.path().join("chat")).ok())
            .collect()
    }

    /// The chat's last seq: what this outbox knows, else the remote store's
    fn known(&self, chat: &str, state: &mut Option<(u64, HashSet<String>)>) -> Result<()> {
        if state.is_none() {
            let pending = self.pending(chat)?;
            let saved = std::fs::read_to_string(self.chat_dir(chat).join("seq")).ok().and_then(|s| s.trim().parse::<u64>().ok());
            let last = match (pending.last().map(|e| e.seq), saved) {
                (Some(seq), _) => seq,
                (None, Some(seq)) => seq.max(self.remote(|r| r.last_seq(chat)).unwrap_or(seq)),
                (None, None) => self.remote(|r| r.last_seq(chat)).context("The remote chat store cannot be reached and this chat's position is not known here yet")?,
            };
            *state = Some((last, pending.into_iter().map(|e| e.id).collect()));
        }
        Ok(())
    }

    fn blob_path(&self, hex: &str) -> PathBuf {
        self.dir.join("blobs").join(hex)
    }

    /// Sends one chat's queue; returns how many events went out
    fn send_chat(&self, chat: &str) -> Result<usize> {
        let pending = self.pending(chat)?;
        if pending.is_empty() {
            return Ok(0);
        }
        for event in &pending {
            for reference in blob_refs(event) {
                let path = self.blob_path(blob_hex(&reference)?);
                if let Ok(bytes) = std::fs::read(&path) {
                    self.remote.put_blob(chat, &bytes)?;
                }
            }
        }
        self.remote.put_events(chat, pending.clone())?;
        self.remote.sync(chat)?;
        let sent_to = pending.last().map_or(0, |e| e.seq);
        // Under the chat's lock: keep what was queued while sending
        let lock = self.lock(chat);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        // Deleted while it was being sent: what was sent goes too
        if !self.chat_dir(chat).join("chat").is_file() {
            self.remote.delete_chat(chat)?;
            return Ok(0);
        }
        let left: Vec<Event> = self.pending(chat)?.into_iter().filter(|e| e.seq > sent_to).collect();
        if left.is_empty() {
            let _ = std::fs::remove_file(self.chat_dir(chat).join("pending.jsonl"));
        } else {
            self.write_pending(chat, &left)?;
        }
        for event in &pending {
            for reference in blob_refs(event) {
                if let Ok(hex) = blob_hex(&reference) {
                    let _ = std::fs::remove_file(self.blob_path(hex));
                }
            }
        }
        Ok(pending.len())
    }

    fn send_all(&self) -> Result<()> {
        for chat in self.queued_chats() {
            match self.send_chat(&chat) {
                Ok(0) => {}
                Ok(_) => {
                    *self.last_sent.lock().unwrap() = Some(now_rfc3339());
                    *self.last_error.lock().unwrap() = None;
                    *self.down_until.lock().unwrap() = None;
                }
                Err(e) => {
                    *self.last_error.lock().unwrap() = Some(format!("{e:#}"));
                    *self.down_until.lock().unwrap() = Some(std::time::Instant::now() + DOWN_FOR);
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn kick(&self) {
        let (flag, condvar) = &self.wake;
        *flag.lock().unwrap() = true;
        condvar.notify_one();
    }
}

fn sender(shared: Weak<Shared>) {
    loop {
        let Some(strong) = shared.upgrade() else { return };
        {
            let (flag, condvar) = &strong.wake;
            let mut woken = flag.lock().unwrap();
            if !*woken {
                woken = condvar.wait_timeout(woken, RETRY).unwrap().0;
            }
            *woken = false;
        }
        if let Err(e) = strong.send_all() {
            tracing::debug!("[Memory] Outbox: remote store not reached, retrying ({e:#})");
        }
        drop(strong);
    }
}

impl EventStore for Outbox {
    fn append(&self, chat: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        for new in &events {
            if let Some(id) = &new.id {
                anyhow::ensure!(valid_client_id(id), "An event id is 1 to 128 visible characters without spaces");
            }
        }
        let shared = &self.shared;
        let lock = shared.lock(chat);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        shared.known(chat, &mut guard)?;
        let (last, ids) = guard.as_mut().context("outbox state")?;
        let now = now_rfc3339();
        let mut ready = Vec::new();
        for mut new in events {
            if new.id.as_ref().is_some_and(|id| ids.contains(id)) {
                continue;
            }
            for reserved in ["v", "id", "chat", "seq", "ts", "kind"] {
                new.data.remove(reserved);
            }
            move_large_fields(&mut new, &|bytes| {
                let (reference, hex) = blob_reference(bytes);
                let path = shared.blob_path(&hex);
                std::fs::create_dir_all(path.parent().context("blob folder")?)?;
                std::fs::write(&path, bytes)?;
                Ok(reference)
            })?;
            let event = Event { v: EVENT_VERSION, id: new.event_id(), chat: chat.to_string(), seq: *last + 1 + ready.len() as u64, ts: new.ts.unwrap_or_else(|| now.clone()), kind: new.kind, data: new.data };
            ready.push(event);
        }
        if ready.is_empty() {
            return Ok(ready);
        }
        let mut queued = shared.pending(chat)?;
        queued.extend(ready.iter().cloned());
        shared.write_pending(chat, &queued)?;
        let dir = shared.chat_dir(chat);
        std::fs::write(dir.join("chat"), chat)?;
        *last = ready.last().map_or(*last, |e| e.seq);
        std::fs::write(dir.join("seq"), last.to_string())?;
        ids.extend(ready.iter().map(|e| e.id.clone()));
        drop(guard);
        shared.kick();
        Ok(ready)
    }

    fn put_events(&self, chat: &str, events: Vec<Event>) -> Result<usize> {
        self.shared.remote.put_events(chat, events)
    }

    fn last_seq(&self, chat: &str) -> Result<u64> {
        let lock = self.shared.lock(chat);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.shared.known(chat, &mut guard)?;
        Ok(guard.as_ref().map_or(0, |s| s.0))
    }

    fn sync(&self, chat: &str) -> Result<()> {
        // The queue file is synced on every write; the remote header follows when sent
        let _ = chat;
        Ok(())
    }

    fn read(&self, chat: &str) -> Result<ReadLog> {
        let mut log = self.shared.remote(|r| r.read(chat))?;
        let have = log.events.last().map_or(0, |e| e.seq);
        log.events.extend(self.shared.pending(chat)?.into_iter().filter(|e| e.seq > have));
        Ok(log)
    }

    fn read_page(&self, chat: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        let queued: Vec<Event> = self.shared.pending(chat)?.into_iter().filter(|e| before_seq.is_none_or(|b| e.seq < b)).collect();
        if queued.len() >= limit {
            let start = queued.len() - limit;
            return Ok(Page { events: queued[start..].to_vec(), more: true });
        }
        let below = queued.first().map(|e| e.seq).or(before_seq);
        let mut page = self.shared.remote(|r| r.read_page(chat, below, limit - queued.len()))?;
        page.events.extend(queued);
        Ok(page)
    }

    fn put_blob(&self, chat: &str, bytes: &[u8]) -> Result<String> {
        self.shared.remote(|r| r.put_blob(chat, bytes))
    }

    fn get_blob(&self, chat: &str, reference: &str) -> Result<Vec<u8>> {
        if let Ok(bytes) = std::fs::read(self.shared.blob_path(blob_hex(reference)?)) {
            return Ok(bytes);
        }
        self.shared.remote(|r| r.get_blob(chat, reference))
    }

    fn delete_chat(&self, chat: &str) -> Result<DeleteReport> {
        let lock = self.shared.lock(chat);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_dir_all(self.shared.chat_dir(chat));
        *guard = None;
        self.shared.remote.delete_chat(chat)
    }

    fn header(&self, chat: &str) -> Result<Option<ChatHeader>> {
        self.shared.remote(|r| r.header(chat))
    }

    fn set_header(&self, chat: &str, change: HeaderChange) -> Result<ChatHeader> {
        let mut header = self.shared.remote(|r| r.set_header(chat, change))?;
        // Events still queued here count too
        let queued = self.shared.pending(chat)?.last().map_or(0, |e| e.seq);
        if queued > header.last_seq {
            header.last_seq = queued;
            self.shared.remote.put_header(&header)?;
        }
        Ok(header)
    }

    fn put_header(&self, header: &ChatHeader) -> Result<()> {
        self.shared.remote(|r| r.put_header(header))
    }

    fn list_chats(&self, filter: &ChatFilter) -> Result<Vec<ChatHeader>> {
        self.shared.remote(|r| r.list_chats(filter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::tests::RamBackend;
    use crate::memory::backends::Generic;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A remote store that can be switched off, like a network drop
    struct Flaky {
        inner: Generic<RamBackend>,
        down: AtomicBool,
    }

    impl Flaky {
        fn check(&self) -> Result<()> {
            anyhow::ensure!(!self.down.load(Ordering::SeqCst), "network down");
            Ok(())
        }
    }

    impl EventStore for Flaky {
        fn append(&self, chat: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
            self.check()?;
            self.inner.append(chat, events)
        }
        fn put_events(&self, chat: &str, events: Vec<Event>) -> Result<usize> {
            self.check()?;
            self.inner.put_events(chat, events)
        }
        fn last_seq(&self, chat: &str) -> Result<u64> {
            self.check()?;
            self.inner.last_seq(chat)
        }
        fn sync(&self, chat: &str) -> Result<()> {
            self.check()?;
            self.inner.sync(chat)
        }
        fn read(&self, chat: &str) -> Result<ReadLog> {
            self.check()?;
            self.inner.read(chat)
        }
        fn read_page(&self, chat: &str, before: Option<u64>, limit: usize) -> Result<Page> {
            self.check()?;
            self.inner.read_page(chat, before, limit)
        }
        fn put_blob(&self, chat: &str, bytes: &[u8]) -> Result<String> {
            self.check()?;
            self.inner.put_blob(chat, bytes)
        }
        fn get_blob(&self, chat: &str, reference: &str) -> Result<Vec<u8>> {
            self.check()?;
            self.inner.get_blob(chat, reference)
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

    fn message(text: &str) -> NewEvent {
        NewEvent::new("message", serde_json::json!({ "role": "user", "text": text }))
    }

    #[test]
    fn test_outbox_store_conformance() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let outbox = Outbox::new(Arc::new(Generic::new(RamBackend::default())), dir.clone());
        crate::memory::store::tests::conformance(&outbox);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_messages_wait_in_the_outbox_while_the_remote_is_down() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false) });
        let outbox = Outbox::new(remote.clone(), dir.clone());
        outbox.append("c", vec![message("one")]).unwrap();
        outbox.flush().unwrap();
        remote.down.store(true, Ordering::SeqCst);
        // The network drops: messages are still accepted, numbered in order, and a retry is stored once
        let big = "b".repeat(crate::memory::store::BLOB_BYTES + 1);
        outbox.append("c", vec![message("two").with_id("m2"), NewEvent::new("tool_result", serde_json::json!({ "result": big }))]).unwrap();
        assert!(outbox.append("c", vec![message("two").with_id("m2")]).unwrap().is_empty());
        assert_eq!(outbox.status().queued_events, 2);
        assert!(outbox.flush().is_err());
        assert!(outbox.status().last_error.is_some());
        // The network is back: everything arrives once, blobs included, and the queue is empty
        remote.down.store(false, Ordering::SeqCst);
        outbox.flush().unwrap();
        let events = remote.inner.read("c").unwrap().events;
        assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(events[1].id, "m2");
        let reference = events[2].data["result"]["blob"].as_str().unwrap();
        assert_eq!(remote.inner.get_blob("c", reference).unwrap(), big.as_bytes());
        assert_eq!(outbox.status().queued_events, 0);
        assert_eq!(remote.inner.header("c").unwrap().unwrap().last_seq, 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_an_unknown_chat_is_refused_while_the_remote_is_down() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true) });
        let outbox = Outbox::new(remote, dir.clone());
        assert!(outbox.append("new-chat", vec![message("x")]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
