//! The outbox in front of a remote primary (a database on another machine, a plugin): a message is
//! first written to a small local queue and sent from there, so a network drop never blocks or
//! loses a message. The queue empties once the remote store has the events.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/outbox/<store>/<session>/pending.jsonl   events not sent yet (full events)
//! <CLUAIZ_HOME>/memory/outbox/<store>/<session>/seq              the session's last seq known here
//! <CLUAIZ_HOME>/memory/outbox/<store>/blobs/<sha256>          blobs not sent yet
//! ```
//!
//! This Engine is the session's only writer, so it numbers new events itself from the last seq it
//! knows (the remote store's, or the queue's). A session never written here while the remote store is
//! down has no known seq: that append fails with a clear error instead of guessing.

use super::{blob_hex, blob_reference, blob_refs, move_large_fields};
use crate::memory::events::{valid_client_id, Event, NewEvent, EVENT_VERSION};
use crate::memory::store::{SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

/// How often the sender retries while the remote store is down
const RETRY: Duration = Duration::from_secs(5);

struct Shared {
    remote: Arc<dyn EventStore>,
    dir: PathBuf,
    /// Per session: last seq known here and the client ids of queued events
    sessions: Mutex<HashMap<String, Arc<Mutex<Option<(u64, HashSet<String>)>>>>>,
    wake: (Mutex<bool>, Condvar),
    last_error: Mutex<Option<String>>,
    last_sent: Mutex<Option<String>>,
    down_until: Mutex<Option<std::time::Instant>>,
    /// After a failed call, reads answer "unavailable" at once for this long instead of waiting for
    /// the network again (`down_for_seconds`); the sender keeps trying in the background
    down_for: Mutex<Duration>,
    /// Per session: how many times it was deleted here. A send that read the queue before a delete
    /// sees the number change and does not keep what it sent
    deletes: Mutex<HashMap<String, u64>>,
}

pub struct Outbox {
    shared: Arc<Shared>,
}

/// What the outbox holds now
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct OutboxStatus {
    pub queued_events: usize,
    pub queued_sessions: usize,
    pub last_sent: Option<String>,
    pub last_error: Option<String>,
}

impl Outbox {
    pub fn new(remote: Arc<dyn EventStore>, dir: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            remote,
            dir,
            sessions: Mutex::new(HashMap::new()),
            wake: (Mutex::new(true), Condvar::new()),
            last_error: Mutex::new(None),
            last_sent: Mutex::new(None),
            down_until: Mutex::new(None),
            down_for: Mutex::new(Duration::from_secs(u64::from(super::config::DEFAULT_DOWN_FOR_SECONDS))),
            deletes: Mutex::new(HashMap::new()),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new().name("cluaiz-outbox".into()).spawn(move || sender(weak)).expect("outbox thread");
        Self { shared }
    }

    /// Sets `down_for_seconds` for this store
    pub fn with_down_for(self, down_for: Duration) -> Self {
        *self.shared.down_for.lock().unwrap() = down_for;
        self
    }

    pub fn status(&self) -> OutboxStatus {
        let mut status = OutboxStatus { last_sent: self.shared.last_sent.lock().unwrap().clone(), last_error: self.shared.last_error.lock().unwrap().clone(), ..Default::default() };
        for session in self.shared.queued_sessions() {
            let count = self.shared.pending(&session).map_or(0, |p| p.len());
            if count > 0 {
                status.queued_sessions += 1;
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
            anyhow::bail!("The remote session store is not reachable now; new messages wait in the outbox");
        }
        let result = call(&*self.remote);
        if result.is_err() {
            *self.down_until.lock().unwrap() = Some(std::time::Instant::now() + *self.down_for.lock().unwrap());
        }
        result
    }

    fn session_dir(&self, session: &str) -> PathBuf {
        self.dir.join(crate::memory::session_stem(session))
    }

    fn lock(&self, session: &str) -> Arc<Mutex<Option<(u64, HashSet<String>)>>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }

    fn pending(&self, session: &str) -> Result<Vec<Event>> {
        let path = self.session_dir(session).join("pending.jsonl");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        // A line cut by a crash is dropped: it was never acknowledged to the caller
        Ok(text.lines().filter_map(|l| serde_json::from_str::<Event>(l).ok()).collect())
    }

    fn write_pending(&self, session: &str, events: &[Event]) -> Result<()> {
        let dir = self.session_dir(session);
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

    fn queued_sessions(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("pending.jsonl").is_file())
            .filter_map(|e| std::fs::read_to_string(e.path().join("session")).ok())
            .collect()
    }

    /// The session's last seq: what this outbox knows, else the remote store's
    fn known(&self, session: &str, state: &mut Option<(u64, HashSet<String>)>) -> Result<()> {
        if state.is_none() {
            let pending = self.pending(session)?;
            let saved = std::fs::read_to_string(self.session_dir(session).join("seq")).ok().and_then(|s| s.trim().parse::<u64>().ok());
            let last = match (pending.last().map(|e| e.seq), saved) {
                (Some(seq), _) => seq,
                (None, Some(seq)) => seq.max(self.remote(|r| r.last_seq(session)).unwrap_or(seq)),
                (None, None) => self.remote(|r| r.last_seq(session)).context("The remote session store cannot be reached and this session's position is not known here yet")?,
            };
            *state = Some((last, pending.into_iter().map(|e| e.id).collect()));
        }
        Ok(())
    }

    /// Keeps the session's header here (`header.json` beside its queue) for reads while the store is down
    fn keep_header(&self, header: &SessionHeader) {
        let dir = self.session_dir(&header.id);
        let write = std::fs::create_dir_all(&dir).map_err(anyhow::Error::from).and_then(|_| {
            let temp = dir.join("header.json.part");
            std::fs::write(&temp, serde_json::to_vec(header)?)?;
            std::fs::write(dir.join("session"), &header.id)?;
            Ok(std::fs::rename(&temp, dir.join("header.json"))?)
        });
        if let Err(e) = write {
            tracing::warn!("⚠️ [Memory] Outbox: the header of {} was not kept here: {:#}", header.id, e);
        }
    }

    fn kept_header(&self, session: &str) -> Option<SessionHeader> {
        serde_json::from_slice(&std::fs::read(self.session_dir(session).join("header.json")).ok()?).ok()
    }

    fn blob_path(&self, hex: &str) -> PathBuf {
        self.dir.join("blobs").join(hex)
    }

    fn deletes(&self, session: &str) -> u64 {
        self.deletes.lock().unwrap_or_else(|e| e.into_inner()).get(session).copied().unwrap_or(0)
    }

    /// Sends one session's queue; returns how many events went out
    fn send_session(&self, session: &str) -> Result<usize> {
        let (pending, deletes) = {
            let lock = self.lock(session);
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            (self.pending(session)?, self.deletes(session))
        };
        if pending.is_empty() {
            return Ok(0);
        }
        let sent = (|| -> Result<()> {
            for event in &pending {
                for reference in blob_refs(event) {
                    let path = self.blob_path(blob_hex(&reference)?);
                    if let Ok(bytes) = std::fs::read(&path) {
                        self.remote.put_blob(session, &bytes)?;
                    }
                }
            }
            // Appended with their ids, not copied with their seqs: another Engine on the same database
            // may have taken these seqs since they were numbered here. The store numbers them after its
            // last event, and an id it already holds (a send that was cut after the write) is skipped.
            let events = pending
                .iter()
                .map(|e| NewEvent { kind: e.kind.clone(), data: e.data.clone(), ts: Some(e.ts.clone()), id: Some(e.id.clone()) })
                .collect();
            self.remote.append(session, events)?;
            self.remote.sync(session)
        })();
        let sent_to = pending.last().map_or(0, |e| e.seq);
        // Under the session's lock: keep what was queued while sending
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        // Deleted while it was being sent (and maybe started again): what was sent goes too, and a
        // new queue of it is sent on the next pass. A failure of such a stale send is not a store
        // that is down
        if self.deletes(session) != deletes || !self.session_dir(session).join("session").is_file() {
            self.remote.delete_session(session)?;
            return Ok(0);
        }
        sent?;
        let left: Vec<Event> = self.pending(session)?.into_iter().filter(|e| e.seq > sent_to).collect();
        if left.is_empty() {
            let _ = std::fs::remove_file(self.session_dir(session).join("pending.jsonl"));
        } else {
            self.write_pending(session, &left)?;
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
        for session in self.queued_sessions() {
            match self.send_session(&session) {
                Ok(0) => {}
                Ok(_) => {
                    *self.last_sent.lock().unwrap() = Some(now_rfc3339());
                    *self.last_error.lock().unwrap() = None;
                    *self.down_until.lock().unwrap() = None;
                }
                Err(e) => {
                    *self.last_error.lock().unwrap() = Some(format!("{e:#}"));
                    *self.down_until.lock().unwrap() = Some(std::time::Instant::now() + *self.down_for.lock().unwrap());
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
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        for new in &events {
            if let Some(id) = &new.id {
                anyhow::ensure!(valid_client_id(id), "An event id is 1 to 128 visible characters without spaces");
            }
        }
        let shared = &self.shared;
        let lock = shared.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        shared.known(session, &mut guard)?;
        let (last, ids) = guard.as_mut().context("outbox state")?;
        let now = now_rfc3339();
        let mut ready = Vec::new();
        for mut new in events {
            if new.id.as_ref().is_some_and(|id| ids.contains(id)) {
                continue;
            }
            for reserved in ["v", "id", "session", "seq", "ts", "kind"] {
                new.data.remove(reserved);
            }
            move_large_fields(&mut new, &|bytes| {
                let (reference, hex) = blob_reference(bytes);
                let path = shared.blob_path(&hex);
                std::fs::create_dir_all(path.parent().context("blob folder")?)?;
                std::fs::write(&path, bytes)?;
                Ok(reference)
            })?;
            let event = Event { v: EVENT_VERSION, id: new.event_id(), session: session.to_string(), seq: *last + 1 + ready.len() as u64, ts: new.ts.unwrap_or_else(|| now.clone()), kind: new.kind, data: new.data };
            ready.push(event);
        }
        if ready.is_empty() {
            return Ok(ready);
        }
        let mut queued = shared.pending(session)?;
        queued.extend(ready.iter().cloned());
        shared.write_pending(session, &queued)?;
        let dir = shared.session_dir(session);
        std::fs::write(dir.join("session"), session)?;
        *last = ready.last().map_or(*last, |e| e.seq);
        std::fs::write(dir.join("seq"), last.to_string())?;
        ids.extend(ready.iter().map(|e| e.id.clone()));
        drop(guard);
        shared.kick();
        Ok(ready)
    }

    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        self.shared.remote.put_events(session, events)
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        let lock = self.shared.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.shared.known(session, &mut guard)?;
        Ok(guard.as_ref().map_or(0, |s| s.0))
    }

    fn sync(&self, session: &str) -> Result<()> {
        // The queue file is synced on every write; the remote header follows when sent
        let _ = session;
        Ok(())
    }

    fn vector_search(&self, query: &crate::memory::embeddings::VectorQuery) -> Result<Option<Vec<crate::memory::embeddings::Hit>>> {
        self.shared.remote(|r| r.vector_search(query))
    }

    fn read(&self, session: &str) -> Result<ReadLog> {
        let mut log = self.shared.remote(|r| r.read(session))?;
        let have = log.events.last().map_or(0, |e| e.seq);
        log.events.extend(self.shared.pending(session)?.into_iter().filter(|e| e.seq > have));
        Ok(log)
    }

    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        let queued: Vec<Event> = self.shared.pending(session)?.into_iter().filter(|e| before_seq.is_none_or(|b| e.seq < b)).collect();
        if queued.len() >= limit {
            let start = queued.len() - limit;
            return Ok(Page { events: queued[start..].to_vec(), more: true });
        }
        let below = queued.first().map(|e| e.seq).or(before_seq);
        let mut page = self.shared.remote(|r| r.read_page(session, below, limit - queued.len()))?;
        page.events.extend(queued);
        Ok(page)
    }

    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        self.shared.remote(|r| r.put_blob(session, bytes))
    }

    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        if let Ok(bytes) = std::fs::read(self.shared.blob_path(blob_hex(reference)?)) {
            return Ok(bytes);
        }
        self.shared.remote(|r| r.get_blob(session, reference))
    }

    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        let lock = self.shared.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::remove_dir_all(self.shared.session_dir(session));
        *self.shared.deletes.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default() += 1;
        *guard = None;
        self.shared.remote.delete_session(session)
    }

    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        match self.shared.remote(|r| r.header(session)) {
            Ok(header) => {
                if let Some(header) = &header {
                    self.shared.keep_header(header);
                }
                Ok(header)
            }
            // Down: the header this machine saw last, so a session used here keeps working (its
            // owner and share still decide who may open it)
            Err(e) => match self.shared.kept_header(session) {
                Some(mut header) => {
                    header.last_seq = header.last_seq.max(self.shared.pending(session)?.last().map_or(0, |e| e.seq));
                    Ok(Some(header))
                }
                None => Err(e),
            },
        }
    }

    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        let mut header = self.shared.remote(|r| r.set_header(session, change))?;
        self.shared.keep_header(&header);
        // Events still queued here count too, and events the sender wrote just now (the store's header
        // follows its events only at the next sync)
        let queued = self.shared.pending(session)?.last().map_or(0, |e| e.seq);
        let stored = self.shared.remote(|r| r.last_seq(session)).unwrap_or(0);
        if queued.max(stored) > header.last_seq {
            header.last_seq = queued.max(stored);
            self.shared.remote.put_header(&header)?;
        }
        Ok(header)
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.shared.remote(|r| r.put_header(header))
    }

    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        self.shared.remote(|r| r.list_sessions(filter))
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
        fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
            self.check()?;
            self.inner.append(session, events)
        }
        fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
            self.check()?;
            self.inner.put_events(session, events)
        }
        fn last_seq(&self, session: &str) -> Result<u64> {
            self.check()?;
            self.inner.last_seq(session)
        }
        fn sync(&self, session: &str) -> Result<()> {
            self.check()?;
            self.inner.sync(session)
        }
        fn read(&self, session: &str) -> Result<ReadLog> {
            self.check()?;
            self.inner.read(session)
        }
        fn read_page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
            self.check()?;
            self.inner.read_page(session, before, limit)
        }
        fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
            self.check()?;
            self.inner.put_blob(session, bytes)
        }
        fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
            self.check()?;
            self.inner.get_blob(session, reference)
        }
        fn delete_session(&self, session: &str) -> Result<DeleteReport> {
            self.inner.delete_session(session)
        }
        fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
            self.check()?;
            self.inner.header(session)
        }
        fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
            self.check()?;
            self.inner.set_header(session, change)
        }
        fn put_header(&self, header: &SessionHeader) -> Result<()> {
            self.inner.put_header(header)
        }
        fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
            self.inner.list_sessions(filter)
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

    /// Two Engines (two outboxes) writing one session of one store: every event once, seqs 1..n
    #[test]
    fn test_two_outboxes_on_one_store_keep_every_event_once() {
        let remote: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let dir = |n: &str| std::env::temp_dir().join(format!("cluaiz-outbox-two-{n}-{}", uuid::Uuid::new_v4().simple()));
        let (da, db) = (dir("a"), dir("b"));
        let (a, b) = (Outbox::new(remote.clone(), da.clone()), Outbox::new(remote.clone(), db.clone()));
        for i in 0..20 {
            a.append("s", vec![message(&format!("a{i}")).with_id(format!("a{i}"))]).unwrap();
            b.append("s", vec![message(&format!("b{i}")).with_id(format!("b{i}"))]).unwrap();
            if i % 3 == 0 {
                a.flush().unwrap();
                b.flush().unwrap();
            }
        }
        a.flush().unwrap();
        b.flush().unwrap();
        let events = remote.read("s").unwrap().events;
        assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=40).collect::<Vec<u64>>());
        let ids: HashSet<String> = events.iter().map(|e| e.id.clone()).collect();
        assert_eq!(ids.len(), 40);
        let _ = std::fs::remove_dir_all(da);
        let _ = std::fs::remove_dir_all(db);
    }

    #[test]
    fn test_down_for_is_the_store_setting() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true) });
        let outbox = Outbox::new(remote.clone(), dir.clone()).with_down_for(std::time::Duration::from_millis(300));
        assert!(outbox.header("c").is_err());
        remote.down.store(false, Ordering::SeqCst);
        // Within down_for the outbox answers at once without asking the remote
        let fast = outbox.header("c").unwrap_err().to_string();
        assert!(fast.contains("not reachable now"), "{fast}");
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(outbox.header("c").is_ok());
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

    /// Run 101: with Postgres stopped, `sessions.put_messages` failed at the header read (access check
    /// and owner claim) before the outbox could take the messages
    #[test]
    fn test_a_session_used_here_keeps_its_header_while_the_remote_is_down() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false) });
        let outbox = Outbox::new(remote.clone(), dir.clone());
        outbox.append("c", vec![message("one")]).unwrap();
        outbox.flush().unwrap();
        outbox.set_header("c", HeaderChange { owner: Some(Some("u_sita".into())), ..Default::default() }).unwrap();
        remote.down.store(true, Ordering::SeqCst);
        outbox.append("c", vec![message("two")]).unwrap();
        let header = outbox.header("c").unwrap().unwrap();
        assert_eq!((header.owner.as_deref(), header.last_seq), (Some("u_sita"), 2));
        // A session never seen here still fails while the store is down
        assert!(outbox.header("other").is_err());
        remote.down.store(false, Ordering::SeqCst);
        outbox.flush().unwrap();
        assert_eq!(remote.inner.read("c").unwrap().events.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_an_unknown_session_is_refused_while_the_remote_is_down() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true) });
        let outbox = Outbox::new(remote, dir.clone());
        assert!(outbox.append("new-session", vec![message("x")]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
