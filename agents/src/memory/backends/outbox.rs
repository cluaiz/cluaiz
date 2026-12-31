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
//! Two programs on one home (the server and a command) share these files: `<store>/locks/` holds the
//! files whose lock one of them takes while it changes a queue, and while it sends.
//!
//! This Engine is the session's only writer, so it numbers new events itself from the last seq it
//! knows (the remote store's, or the queue's). A session never written here while the remote store is
//! down has no known seq: that append fails with a clear error instead of guessing.

use super::{blob_hex, blob_reference, blob_refs, move_large_fields};
use crate::memory::unreadable;
use crate::memory::events::{valid_client_id, Event, NewEvent, EVENT_VERSION};
use crate::memory::store::{SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

#[path = "outbox_sessions.rs"]
mod sessions;

/// Record operations share the existing session queue format.
const RECORDS: &str = "_record_operations";
fn record_session(session: &str) -> bool { crate::memory::session_stem(session).eq_ignore_ascii_case(RECORDS) }

/// Reads tried without the lock across the remote call before one that holds it
const OPTIMISTIC_TRIES: usize = 2;

/// A remote log with the queued events after it: those after its last seq whose id it does not
/// hold yet (an event the sender appended, maybe under another number, but did not take out of the
/// queue yet), in seq order
fn with_queue(mut log: ReadLog, queued: Vec<Event>) -> ReadLog {
    let have = log.events.last().map_or(0, |e| e.seq);
    let sent: HashSet<String> = log.events.iter().map(|e| e.id.clone()).collect();
    log.events.extend(queued.into_iter().filter(|e| e.seq > have && !sent.contains(&e.id)));
    log
}

/// How often the sender retries while the remote store is down.
const RETRY: Duration = Duration::from_secs(5);

#[derive(Default)]
struct QueueState {
    sessions: Mutex<HashMap<String, Arc<Mutex<Option<(u64, HashSet<String>)>>>>>,
    sender: Mutex<()>,
    deletes: Mutex<HashMap<String, u64>>,
    /// Per session: moves (under the session's lock) whenever events leave the queue or the session
    /// is deleted; a read that saw no move between its two looks saw what a locked read sees
    changes: Mutex<HashMap<String, u64>>,
}
static QUEUES: std::sync::LazyLock<Mutex<HashMap<PathBuf, Weak<QueueState>>>> = std::sync::LazyLock::new(Default::default);
fn queue_state(dir: &std::path::Path) -> Arc<QueueState> {
    let mut queues = QUEUES.lock().unwrap_or_else(|error| error.into_inner());
    let slot = queues.entry(dir.to_owned()).or_default();
    let queue = slot.upgrade().unwrap_or_else(|| Arc::new(QueueState::default()));
    *slot = Arc::downgrade(&queue);
    queue
}

struct Shared {
    remote: Arc<dyn EventStore>,
    dir: PathBuf,
    /// Per session: last seq known here and the client ids of queued events
    queue: Arc<QueueState>,
    stopping: std::sync::atomic::AtomicBool,
    wake: (Mutex<bool>, Condvar),
    last_error: Mutex<Option<String>>,
    last_sent: Mutex<Option<String>>,
    down_until: Mutex<Option<std::time::Instant>>,
    /// After a failed call, reads answer "unavailable" at once for this long instead of waiting for
    /// the network again (`down_for_seconds`); the sender keeps trying in the background
    down_for: Mutex<Duration>,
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
        let queue = queue_state(&dir);
        Self::with_state(remote, dir, queue)
    }

    fn with_state(remote: Arc<dyn EventStore>, dir: PathBuf, queue: Arc<QueueState>) -> Self {
        let shared = Arc::new(Shared {
            remote,
            queue,
            dir,
            stopping: std::sync::atomic::AtomicBool::new(false),
            wake: (Mutex::new(true), Condvar::new()),
            last_error: Mutex::new(None),
            last_sent: Mutex::new(None),
            down_until: Mutex::new(None),
            down_for: Mutex::new(Duration::from_secs(u64::from(super::config::DEFAULT_DOWN_FOR_SECONDS))),
        });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new().name("cluaiz-outbox".into()).spawn(move || sender(weak)).expect("outbox thread");
        Self { shared }
    }

    fn enqueue_record(&self, new: NewEvent) -> Result<()> {
        let shared = &self.shared;
        let lock = shared.lock(RECORDS);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file = shared.lock_file(&lock_name(RECORDS));
        shared.known(RECORDS, &mut guard)?;
        let (last, ids) = guard.as_mut().context("record outbox state")?;
        let mut pending = shared.pending(RECORDS)?;
        shared.follow(RECORDS, &pending, last, ids);
        let event = Event { v: EVENT_VERSION, id: new.event_id(), session: RECORDS.into(), seq: *last + 1, ts: now_rfc3339(), kind: new.kind, data: new.data };
        pending.push(event.clone());
        shared.write_pending(RECORDS, &pending)?;
        *last = event.seq;
        ids.insert(event.id);
        let dir = shared.session_dir(RECORDS);
        std::fs::write(dir.join("session"), RECORDS)?;
        std::fs::write(dir.join("seq"), event.seq.to_string())?;
        drop(guard);
        shared.kick();
        Ok(())
    }

    /// Sets `down_for_seconds` for this store
    pub fn with_down_for(self, down_for: Duration) -> Self {
        *self.shared.down_for.lock().unwrap() = down_for;
        self
    }

    pub fn status(&self) -> OutboxStatus {
        let mut status = OutboxStatus { last_sent: self.shared.last_sent.lock().unwrap().clone(), last_error: self.shared.last_error.lock().unwrap().clone(), ..Default::default() };
        for session in self.shared.queued_sessions(false).unwrap_or_default() {
            let count = self.shared.pending(&session).map_or(0, |p| p.len());
            if count > 0 {
                status.queued_sessions += 1;
                status.queued_events += count;
            }
        }
        status
    }

    /// Sends what is queued now, waiting for the answer (best-effort queue discovery)
    pub fn flush(&self) -> Result<()> { self.shared.send_all(false) }

    /// Offline switch: a queue that cannot be enumerated must stop the switch.
    pub(super) fn flush_for_switch(&self) -> Result<()> { self.shared.send_all(true) }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        self.shared.stopping.store(true, std::sync::atomic::Ordering::Release);
        self.shared.kick();
    }
}

/// The lock file of a session's queue: one of 256, so deleted sessions leave none behind
fn lock_name(session: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:02x}", Sha256::digest(crate::memory::session_stem(session).as_bytes())[0])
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
        // One record that cannot be read is not a store that is down
        if result.as_ref().is_err_and(|error| !unreadable::is(error)) {
            *self.down_until.lock().unwrap() = Some(std::time::Instant::now() + *self.down_for.lock().unwrap());
        }
        result
    }

    fn session_dir(&self, session: &str) -> PathBuf {
        self.dir.join(crate::memory::session_stem(session))
    }

    fn lock(&self, session: &str) -> Arc<Mutex<Option<(u64, HashSet<String>)>>> {
        self.queue.sessions.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }

    /// Held until it is dropped, or until this program ends. The caller holds the mutex that belongs to it, so
    /// two threads of one program never wait for each other here. A disk that knows no locks goes on without one
    fn lock_file(&self, name: &str) -> Option<std::fs::File> {
        let dir = self.dir.join("locks");
        let locked = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(name)))
            .and_then(|file| file.lock().map(|()| file));
        locked.inspect_err(|e| tracing::warn!("⚠️ [Memory] Outbox: no lock between programs: {e}")).ok()
    }

    /// Takes in what another program on this home queued since: its last position and its event ids
    fn follow(&self, session: &str, pending: &[Event], last: &mut u64, ids: &mut HashSet<String>) {
        let saved = std::fs::read_to_string(self.session_dir(session).join("seq")).ok().and_then(|s| s.trim().parse::<u64>().ok());
        *last = (*last).max(saved.unwrap_or(0)).max(pending.last().map_or(0, |e| e.seq));
        ids.extend(pending.iter().map(|e| e.id.clone()));
    }

    fn pending(&self, session: &str) -> Result<Vec<Event>> {
        let path = self.session_dir(session).join("pending.jsonl");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        // A crash may cut the last write. Never discard a malformed complete event.
        let mut events = Vec::new();
        for line in text.split_inclusive('\n') {
            match serde_json::from_str::<Event>(line) {
                Ok(event) => events.push(event),
                Err(_) if !line.ends_with('\n') => break,
                Err(error) => return Err(error).context("Unreadable queued event"),
            }
        }
        Ok(events)
    }

    fn write_pending(&self, session: &str, events: &[Event]) -> Result<()> {
        let dir = self.session_dir(session);
        std::fs::create_dir_all(&dir)?;
        let temp = crate::memory::part_of(&dir.join("pending.jsonl"));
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

    /// The session's last seq: what this outbox knows, else the remote store's
    fn known(&self, session: &str, state: &mut Option<(u64, HashSet<String>)>) -> Result<()> {
        if state.is_none() {
            let pending = self.pending(session)?;
            let saved = std::fs::read_to_string(self.session_dir(session).join("seq")).ok().and_then(|s| s.trim().parse::<u64>().ok());
            let last = match (pending.last().map(|e| e.seq), saved) {
                (Some(seq), _) => seq,
                (None, Some(seq)) if session == RECORDS => seq,
                (None, Some(seq)) => seq.max(self.remote(|r| r.last_seq(session)).unwrap_or(seq)),
                (None, None) if session == RECORDS => 0,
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
            let temp = crate::memory::part_of(&dir.join("header.json"));
            std::fs::write(&temp, cluaiz_core::later::saved(|| serde_json::to_vec(header))?)?;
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
        self.queue.deletes.lock().unwrap_or_else(|e| e.into_inner()).get(session).copied().unwrap_or(0)
    }

    /// The session's change counter (taken under the session's lock)
    fn changes(&self, session: &str) -> u64 {
        self.queue.changes.lock().unwrap_or_else(|e| e.into_inner()).get(session).copied().unwrap_or(0)
    }

    /// Moves the change counter; called under the session's lock
    fn changed(&self, session: &str) {
        *self.queue.changes.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default() += 1;
    }

    /// Sends one session's queue; returns how many events went out
    fn send_records(&self) -> Result<usize> {
        let lock = self.lock(RECORDS);
        let pending = {
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _file = self.lock_file(&lock_name(RECORDS));
            self.pending(RECORDS)?
        };
        for event in &pending {
            let field = |name: &str| event.data.get("record").and_then(|record| record.get(name)).and_then(serde_json::Value::as_str).with_context(|| format!("Record operation missing {name}"));
            match event.kind.as_str() {
                "record.put" => self.remote.put_record(field("kind")?, field("id")?, field("org")?, field("body")?)?,
                "record.delete" => self.remote.delete_record(field("kind")?, field("id")?)?,
                _ => anyhow::bail!("Unknown queued record operation"),
            }
        }
        if !pending.is_empty() {
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _file = self.lock_file(&lock_name(RECORDS));
            let sent: HashSet<&str> = pending.iter().map(|event| event.id.as_str()).collect();
            let left = self.pending(RECORDS)?.into_iter().filter(|event| !sent.contains(event.id.as_str())).collect::<Vec<_>>();
            self.write_pending(RECORDS, &left)?;
        }
        Ok(pending.len())
    }

    fn send_session(&self, session: &str) -> Result<usize> {
        if session == RECORDS { return self.send_records(); }
        let (pending, deletes) = {
            let lock = self.lock(session);
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let _file = self.lock_file(&lock_name(session));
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
            // Deleted since the queue was read: the events are not appended. A delete that lands
            // during the append itself is caught below, under the lock, and the sent events are
            // deleted again.
            {
                let lock = self.lock(session);
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                anyhow::ensure!(self.deletes(session) == deletes, "deleted while queued");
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
        let sent_ids: HashSet<&str> = pending.iter().map(|e| e.id.as_str()).collect();
        // Under the session's lock: keep what was queued while sending
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file = self.lock_file(&lock_name(session));
        // Deleted while it was being sent (and maybe started again): what was sent goes too, and a
        // new queue of it is sent on the next pass. A failure of such a stale send is not a store
        // that is down
        if self.deletes(session) != deletes || !self.session_dir(session).join("session").is_file() {
            self.changed(session);
            self.remote.delete_session(session)?;
            return Ok(0);
        }
        sent?;
        self.changed(session);
        let left: Vec<Event> = self.pending(session)?.into_iter().filter(|e| !sent_ids.contains(e.id.as_str())).collect();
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

    fn send_all(&self, strict: bool) -> Result<()> {
        let _sender = self.queue.sender.lock().unwrap_or_else(|error| error.into_inner());
        if self.stopping.load(std::sync::atomic::Ordering::Acquire) { return Ok(()); }
        // One program sends at a time: an older value of a record never lands after a newer one
        let _file = self.lock_file("sending");
        for session in self.queued_sessions(strict)? {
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
        if strong.stopping.load(std::sync::atomic::Ordering::Acquire) { return; }
        if let Err(e) = strong.send_all(false) {
            tracing::debug!("[Memory] Outbox: remote store not reached, retrying ({e:#})");
        }
        drop(strong);
    }
}

impl EventStore for Outbox {
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
        self.enqueue_record(NewEvent::new("record.put", serde_json::json!({ "record": { "kind": kind, "id": id, "org": org, "body": body } })))?;
        Ok(())
    }
    fn delete_record(&self, kind: &str, id: &str) -> Result<()> {
        self.enqueue_record(NewEvent::new("record.delete", serde_json::json!({ "record": { "kind": kind, "id": id } })))?;
        Ok(())
    }
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> {
        self.flush()?;
        self.shared.remote(|remote| remote.record(kind, id))
    }
    fn records(&self, kind: &str) -> Result<Vec<String>> {
        self.flush()?;
        self.shared.remote(|remote| remote.records(kind))
    }

    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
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
        let _file = shared.lock_file(&lock_name(session));
        shared.known(session, &mut guard)?;
        let (last, ids) = guard.as_mut().context("outbox state")?;
        let mut queued = shared.pending(session)?;
        shared.follow(session, &queued, last, ids);
        let now = now_rfc3339();
        let mut ready = Vec::new();
        for mut new in events {
            if new.id.as_ref().is_some_and(|id| ids.contains(id)) {
                continue;
            }
            for reserved in ["v", "id", "session", "seq", "ts", "kind"] {
                new.data.remove(reserved);
            }
            if session != RECORDS { move_large_fields(&mut new, &|bytes| {
                let (reference, hex) = blob_reference(bytes);
                let path = shared.blob_path(&hex);
                std::fs::create_dir_all(path.parent().context("blob folder")?)?;
                std::fs::write(&path, bytes)?;
                Ok(reference)
            })?; }
            let event = Event { v: EVENT_VERSION, id: new.event_id(), session: session.to_string(), seq: *last + 1 + ready.len() as u64, ts: new.ts.unwrap_or_else(|| now.clone()), kind: new.kind, data: new.data };
            ready.push(event);
        }
        if ready.is_empty() {
            return Ok(ready);
        }
        queued.extend(ready.iter().cloned());
        // The session marker goes first: a queue without it is sent as a deleted session
        let dir = shared.session_dir(session);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("session"), session)?;
        shared.write_pending(session, &queued)?;
        // Queued from here on: the position and ids follow, so a retry with the same ids is skipped
        *last = ready.last().map_or(*last, |e| e.seq);
        ids.extend(ready.iter().map(|e| e.id.clone()));
        // The queue holds this seq too; the file only matters once the queue is sent
        if let Err(e) = std::fs::write(dir.join("seq"), last.to_string()) {
            tracing::warn!("⚠️ [Memory] Outbox: the position of {} was not saved here: {}", session, e);
        }
        drop(guard);
        shared.kick();
        Ok(ready)
    }

    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        self.shared.remote.put_events(session, events)
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        let lock = self.shared.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.shared.known(session, &mut guard)?;
        Ok(guard.as_ref().map_or(0, |s| s.0))
    }

    fn sync(&self, session: &str) -> Result<()> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        // The queue file is synced on every write; the remote header follows when sent
        let _ = session;
        Ok(())
    }

    fn vector_search(&self, query: &crate::memory::embeddings::VectorQuery) -> Result<Option<Vec<crate::memory::embeddings::Hit>>> {
        self.shared.remote(|r| r.vector_search(query))
    }

    fn read(&self, session: &str) -> Result<ReadLog> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        // An optimistic read: the change counter under the session's lock, the remote log without the
        // lock, then the counter again under the lock. Unchanged, nothing left the queue and nothing
        // was deleted meanwhile, so the remote log and the queue as it is now are what a fully locked
        // read gives. Changed, it is tried again; the last try holds the lock across the remote read,
        // which is always right. The counter moves only when a send succeeds or a session is deleted,
        // so a store that is down does not make reads take the lock: its read fails at once.
        let lock = self.shared.lock(session);
        for attempt in 0..OPTIMISTIC_TRIES + 1 {
            if attempt == OPTIMISTIC_TRIES {
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let log = self.shared.remote(|r| r.read(session))?;
                return Ok(with_queue(log, self.shared.pending(session)?));
            }
            let seen = {
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                self.shared.changes(session)
            };
            let log = self.shared.remote(|r| r.read(session))?;
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.shared.changes(session) == seen {
                return Ok(with_queue(log, self.shared.pending(session)?));
            }
        }
        unreachable!("the last try returns")
    }

    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        // As `read`: the queue and the counter under the lock, the remote page below the oldest queued
        // event without it, the counter again; the page is joined with the queue it was bounded by
        let lock = self.shared.lock(session);
        for attempt in 0..OPTIMISTIC_TRIES + 1 {
            let locked = attempt == OPTIMISTIC_TRIES;
            let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            let seen = self.shared.changes(session);
            let mut queued: Vec<Event> = self.shared.pending(session)?.into_iter().filter(|e| before_seq.is_none_or(|b| e.seq < b)).collect();
            let guard = if locked { Some(guard) } else { drop(guard); None };
            if queued.len() >= limit {
                let start = queued.len() - limit;
                return Ok(Page { events: queued[start..].to_vec(), more: true });
            }
            let below = queued.first().map(|e| e.seq).or(before_seq);
            let mut page = self.shared.remote(|r| r.read_page(session, below, limit - queued.len()))?;
            if !locked {
                let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                if self.shared.changes(session) != seen {
                    continue;
                }
            }
            drop(guard);
            let sent: HashSet<&str> = page.events.iter().map(|e| e.id.as_str()).collect();
            queued.retain(|e| !sent.contains(e.id.as_str()));
            page.events.extend(queued);
            return Ok(page);
        }
        unreachable!("the last try returns")
    }

    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        self.shared.remote(|r| r.put_blob(session, bytes))
    }

    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        if let Ok(bytes) = std::fs::read(self.shared.blob_path(blob_hex(reference)?)) {
            return Ok(bytes);
        }
        self.shared.remote(|r| r.get_blob(session, reference))
    }

    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        let lock = self.shared.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let _file = self.shared.lock_file(&lock_name(session));
        let dir = self.shared.session_dir(session);
        let mut local = DeleteReport::default();
        match std::fs::read_dir(&dir) {
            Ok(entries) => for entry in entries {
                let metadata = match entry?.metadata() {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.into()),
                };
                if metadata.is_file() { local.files += 1; local.bytes += metadata.len(); }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error.into()),
        }
        match std::fs::remove_dir_all(&dir) { Ok(()) => {}, Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}, Err(error) => return Err(error.into()) }
        *self.shared.queue.deletes.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default() += 1;
        self.shared.changed(session);
        *guard = None;
        let mut report = self.shared.remote.delete_session(session)?;
        report.files += local.files; report.bytes += local.bytes;
        Ok(report)
    }

    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        match self.shared.remote(|r| r.header(session)) {
            Ok(header) => {
                if let Some(header) = &header {
                    self.shared.keep_header(header);
                }
                Ok(header)
            }
            Err(e) if unreadable::is(&e) => Err(e),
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
        anyhow::ensure!(!record_session(session), "The record outbox is not a chat session");
        let mut header = self.shared.remote(|r| r.set_header(session, change.clone()))?;
        // Kept at once: a store that drops before the last seq is written must not leave the old owner
        // or share here, where it decides who may open the session
        self.shared.keep_header(&header);
        // Events still queued here count too, and events the sender wrote just now (the store's header
        // follows its events only at the next sync)
        let queued = self.shared.pending(session)?.last().map_or(0, |e| e.seq);
        let stored = self.shared.remote(|r| r.last_seq(session)).unwrap_or(0);
        if queued.max(stored) > header.last_seq {
            // Read again just before the write, so a change another call made meanwhile is kept, and
            // this call's own change applied to it again in case the read is older than its write
            // (a short window between this read and the write remains)
            if let Ok(Some(mut fresh)) = self.shared.remote.header(session) {
                change.apply(&mut fresh);
                fresh.last_seq = fresh.last_seq.max(header.last_seq);
                header = fresh;
            }
            header.last_seq = header.last_seq.max(queued.max(stored));
            self.shared.remote.put_header(&header)?;
        }
        self.shared.keep_header(&header);
        Ok(header)
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        anyhow::ensure!(!record_session(&header.id), "The record outbox is not a chat session");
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
    pub(super) struct Flaky {
        pub(super) inner: Generic<RamBackend>,
        pub(super) down: AtomicBool,
        pub(super) pause_put: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    }

    impl Flaky {
        fn check(&self) -> Result<()> {
            anyhow::ensure!(!self.down.load(Ordering::SeqCst), "network down");
            Ok(())
        }
    }

    impl EventStore for Flaky {
        fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
            self.check()?;
            let pause = self.pause_put.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some((entered, release)) = pause { entered.send(())?; release.recv()?; }
            self.inner.put_record(kind, id, org, body)
        }
        fn record(&self, kind: &str, id: &str) -> Result<Option<String>> { self.check()?; self.inner.record(kind, id) }
        fn records(&self, kind: &str) -> Result<Vec<String>> { self.check()?; self.inner.records(kind) }
        fn delete_record(&self, kind: &str, id: &str) -> Result<()> { self.check()?; self.inner.delete_record(kind, id) }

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

    pub(super) fn message(text: &str) -> NewEvent {
        NewEvent::new("message", serde_json::json!({ "role": "user", "text": text }))
    }

    /// Each with a queue state of its own, as the server and a command on one home have
    #[test]
    fn two_programs_on_one_home_lose_no_record_and_no_event() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-two-{}", uuid::Uuid::new_v4().simple()));
        let remote: Arc<dyn EventStore> = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(None) });
        let program = || Outbox::with_state(remote.clone(), dir.clone(), Arc::new(QueueState::default()));
        let (one, two) = (program(), program());
        std::thread::scope(|scope| -> Result<()> {
            let work: Vec<_> = [("a", &one), ("b", &two)].into_iter().map(|(name, outbox)| scope.spawn(move || -> Result<()> {
                for n in 0..100 {
                    outbox.put_record("note", &format!("{name}{n}"), "org", "{}")?;
                    outbox.append("s1", vec![message(&format!("{name}{n}"))])?;
                }
                Ok(())
            })).collect();
            for part in work { part.join().expect("a program")?; }
            Ok(())
        })?;
        one.flush()?;
        two.flush()?;
        for name in ["a", "b"] {
            for n in 0..100 { assert!(remote.record("note", &format!("{name}{n}"))?.is_some(), "record {name}{n}"); }
        }
        let mut said: Vec<String> = remote.read("s1")?.events.iter().map(|e| e.data["text"].as_str().unwrap_or_default().to_string()).collect();
        said.sort();
        let mut all: Vec<String> = ["a", "b"].iter().flat_map(|name| (0..100).map(move |n| format!("{name}{n}"))).collect();
        all.sort();
        assert_eq!(said, all, "each message once");
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[test]
    fn test_delete_reports_queued_only_files() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-delete-{}", uuid::Uuid::new_v4().simple()));
        let remote: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let outbox = Outbox::new(remote.clone(), dir.clone());
        let sender = outbox.shared.queue.sender.lock().unwrap();
        outbox.append("queued", vec![message("kept locally")]).unwrap();
        assert!(remote.read("queued").unwrap().events.is_empty());
        assert_eq!(outbox.read("queued").unwrap().events.len(), 1);
        let report = outbox.delete_session("queued").unwrap();
        assert!(report.files >= 1);
        assert!(report.bytes > 0);
        assert!(outbox.read("queued").unwrap().events.is_empty());
        assert!(!outbox.shared.session_dir("queued").exists());
        assert_eq!(outbox.append("queued", vec![message("new")]).unwrap()[0].seq, 1);
        drop(sender);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A queued event the remote log already holds (sent, not yet taken out of the queue, maybe
    /// under another number) is not given twice
    #[test]
    fn a_queued_event_the_remote_log_holds_is_given_once() {
        let event = |seq: u64, id: &str| Event { v: EVENT_VERSION, id: id.into(), session: "s".into(), seq, ts: now_rfc3339(), kind: "message".into(), data: serde_json::Map::new() };
        let log = ReadLog { events: vec![event(1, "a"), event(2, "b")], skipped_lines: 0 };
        let joined = with_queue(log, vec![event(3, "b"), event(4, "c")]);
        assert_eq!(joined.events.iter().map(|e| (e.seq, e.id.as_str())).collect::<Vec<_>>(), [(1, "a"), (2, "b"), (4, "c")]);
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
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true), pause_put: Mutex::new(None) });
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
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(None) });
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

    /// A queued message is accepted once even when its position file cannot be written: the caller
    /// gets success, and a retry with the same id is not queued a second time
    #[test]
    fn test_a_queued_message_is_kept_once_when_its_position_file_fails() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true), pause_put: Mutex::new(None) });
        let outbox = Outbox::new(remote.clone(), dir.clone());
        // A folder where the position file goes makes its write fail, like a full or read-only disk
        std::fs::create_dir_all(outbox.shared.session_dir("c").join("seq")).unwrap();
        // A new session while the remote is down: its position is known here as empty
        let lock = outbox.shared.lock("c");
        *lock.lock().unwrap() = Some((0, HashSet::new()));
        assert_eq!(outbox.append("c", vec![message("one").with_id("m1")]).unwrap().len(), 1);
        assert!(outbox.append("c", vec![message("one").with_id("m1")]).unwrap().is_empty());
        assert_eq!(outbox.status().queued_events, 1);
        remote.down.store(false, Ordering::SeqCst);
        outbox.flush().unwrap();
        assert_eq!(remote.inner.read("c").unwrap().events.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Run 101: with Postgres stopped, `sessions.put_messages` failed at the header read (access check
    /// and owner claim) before the outbox could take the messages
    #[test]
    fn test_a_session_used_here_keeps_its_header_while_the_remote_is_down() {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(None) });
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
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true), pause_put: Mutex::new(None) });
        let outbox = Outbox::new(remote, dir.clone());
        assert!(outbox.append("new-session", vec![message("x")]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
#[path = "test_outbox_records.rs"]
mod record_tests;

#[cfg(test)]
#[path = "test_outbox_reads.rs"]
mod read_tests;
