//! Where a session's events live. `EventStore` is the backend contract; `JsonlStore` is the built-in
//! backend (JSON lines per session, zstd for closed segments, content-addressed blobs).
//!
//! Durability: every append is written and flushed when it happens; `sync` (called at the end of a
//! turn) asks the OS to put it on disk. A line cut short by a crash is skipped and reported when
//! the log is read, so the rest of the session stays readable.

use super::events::{Event, NewEvent, EVENT_VERSION};
use super::unreadable;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

#[path = "store_files.rs"]
mod files;
#[path = "store_headers.rs"]
mod headers;

/// A segment is closed (and compressed) past this size
pub const SEGMENT_BYTES: u64 = 8 * 1024 * 1024;
/// String fields longer than this go into blobs, referenced from the event
pub const BLOB_BYTES: usize = 8 * 1024;

/// Ids remembered per session for retries, besides the open segment
const RECENT_IDS: usize = 10_000;

/// Sessions whose parsed log stays in RAM (least recently read dropped first)
const HOT_LOGS: usize = 4;

/// A session's events as read, with the lines that could not be read
#[derive(Debug, Default, Clone)]
pub struct ReadLog {
    pub events: Vec<Event>,
    /// Lines that were not valid events (a crash during an append leaves a cut last line)
    pub skipped_lines: usize,
}

/// What deleting a session removed
#[derive(Debug, Default, Serialize)]
pub struct DeleteReport {
    pub files: usize,
    pub bytes: u64,
}

/// A session's header, kept beside its log: what a session list shows without reading the log
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionHeader {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The project the session belongs to (`None`: no project)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// RFC 3339, UTC
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub updated: String,
    /// Seq of the last event when the header was last written
    #[serde(default)]
    pub last_seq: u64,
    /// The client's own fields for this session (pinned, tags, model, …), kept as sent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<Value>,
    /// The organisation the session belongs to (`None`: the owner's personal organisation)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
    /// The user who made it (`None`: the local user)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Other users who may open it (`share: members`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// Who may open it: `owner` (default), `members`, or `org` (every member of `org_id`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// What it is: `chat` (default), `agent` (an agent's own conversation inside `parent`) or `run`
    /// (one run of an automation)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The session this one belongs to (an agent's session, a run's automation session)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The automation a `run` session is a run of (its name)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<String>,
    /// A run session's record: status, inputs, outputs, error, times (docs/automation/runs.md)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<Value>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

/// Which sessions `list_sessions` returns
#[derive(Debug, Default, Clone)]
pub struct SessionFilter {
    /// Only the sessions of this project
    pub project_id: Option<String>,
    /// Only the sessions whose header names this session as `parent` (an automation's runs and chats)
    pub parent: Option<String>,
    /// Only the sessions of these kinds; a header without a kind is `chat`. Empty: every kind
    pub kinds: Vec<String>,
}

impl SessionFilter {
    /// The one test every backend applies to a header
    pub fn matches(&self, header: &SessionHeader) -> bool {
        let kind = header.kind.as_deref().unwrap_or("chat");
        self.project_id.as_ref().is_none_or(|project| header.project_id.as_ref() == Some(project))
            && self.parent.as_ref().is_none_or(|parent| header.parent.as_ref() == Some(parent))
            && (self.kinds.is_empty() || self.kinds.iter().any(|k| k == kind))
    }
}

/// Fields a header change sets; `None` leaves a field as it is, `Some(None)` clears it
#[derive(Debug, Default, Clone)]
pub struct HeaderChange {
    pub title: Option<Option<String>>,
    pub project_id: Option<Option<String>>,
    pub app: Option<Option<Value>>,
    pub org_id: Option<Option<String>>,
    pub owner: Option<Option<String>>,
    pub members: Option<Vec<String>>,
    pub share: Option<Option<String>>,
    pub kind: Option<Option<String>>,
    pub parent: Option<Option<String>>,
    pub automation: Option<Option<String>>,
    pub run: Option<Option<Value>>,
}

impl HeaderChange {
    /// Sets the fields this change names on `header`
    pub fn apply(self, header: &mut SessionHeader) {
        if let Some(title) = self.title {
            header.title = title;
        }
        if let Some(project) = self.project_id {
            header.project_id = project;
        }
        if let Some(app) = self.app {
            header.app = app;
        }
        if let Some(org) = self.org_id {
            header.org_id = org;
        }
        if let Some(owner) = self.owner {
            header.owner = owner;
        }
        if let Some(members) = self.members {
            header.members = members;
        }
        if let Some(share) = self.share {
            header.share = share;
        }
        if let Some(kind) = self.kind {
            header.kind = kind;
        }
        if let Some(parent) = self.parent {
            header.parent = parent;
        }
        if let Some(automation) = self.automation {
            header.automation = automation;
        }
        if let Some(run) = self.run {
            header.run = run;
        }
    }
}

/// Up to `limit` events before `before_seq` (all when `None`), oldest first
#[derive(Debug, Default, Clone)]
pub struct Page {
    pub events: Vec<Event>,
    /// Older events exist before the first one returned
    pub more: bool,
}

/// Keeps the last `limit` events with seq below `before`
fn page_of(events: &[Event], before: Option<u64>, limit: usize) -> Page {
    let end = match before {
        Some(seq) => events.partition_point(|e| e.seq < seq),
        None => events.len(),
    };
    let start = end.saturating_sub(limit);
    Page { events: events[start..end].to_vec(), more: start > 0 }
}

/// Events of another store to add after `next_seq - 1`: older ones are already here (a repeat of
/// a copy is harmless); a gap means events are missing and is refused
pub fn fresh_events(session: &str, next_seq: u64, mut events: Vec<Event>) -> Result<Vec<Event>> {
    events.sort_by_key(|e| e.seq);
    events.retain(|e| e.seq >= next_seq);
    events.dedup_by_key(|e| e.seq);
    for (i, event) in events.iter_mut().enumerate() {
        anyhow::ensure!(event.seq == next_seq + i as u64, "Events of session {session} are missing before seq {}", event.seq);
        event.session = session.to_string();
    }
    Ok(events)
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The backend contract. Every backend must pass `tests::conformance`.
pub trait EventStore: Send + Sync {
    /// Record primitives are supported by database stores; other stores fail explicitly.
    fn put_record(&self, _kind: &str, _id: &str, _org: &str, _body: &str) -> Result<()> { anyhow::bail!("This store does not support records") }
    fn record(&self, _kind: &str, _id: &str) -> Result<Option<String>> { anyhow::bail!("This store does not support records") }
    fn records(&self, _kind: &str) -> Result<Vec<String>> { anyhow::bail!("This store does not support records") }
    fn delete_record(&self, _kind: &str, _id: &str) -> Result<()> { anyhow::bail!("This store does not support records") }

    /// Appends events to the session's log, giving each its seq and time, and its id unless the client
    /// gave one. An event whose client id is already stored is skipped and not returned.
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>>;
    /// Adds events copied from another store, keeping their id, seq and time. Events at or below
    /// the session's last seq are skipped, so sending a copy twice is harmless. Returns how many
    /// were added.
    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize>;
    /// Seq of the session's last event (0: none)
    fn last_seq(&self, session: &str) -> Result<u64>;
    /// Makes the session's appended events durable (end of a turn)
    fn sync(&self, session: &str) -> Result<()>;
    /// All events of the session, oldest first
    fn read(&self, session: &str) -> Result<ReadLog>;
    /// The same, shared: a backend may keep the logs of hot sessions in RAM, so a request does not
    /// parse the whole log again
    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        Ok(Arc::new(self.read(session)?))
    }
    /// Searches vectors inside the store when it can (pgvector, a plugin); None: the Engine searches
    /// (`embeddings::search`). Asked only when `embeddings.search.backend_native` is on.
    fn vector_search(&self, _query: &super::embeddings::VectorQuery) -> Result<Option<Vec<super::embeddings::Hit>>> {
        Ok(None)
    }
    /// Stores bytes by content; returns the reference (`sha256:<hex>`)
    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String>;
    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>>;
    /// Removes the session's log and header (blobs are shared by content and stay)
    fn delete_session(&self, session: &str) -> Result<DeleteReport>;
    /// The last `limit` events before `before_seq` (the newest when `None`), oldest first. A backend
    /// should read from the end, so opening a long session does not cost its whole log.
    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        Ok(page_of(&self.read_shared(session)?.events, before_seq, limit))
    }
    /// The session's header (`None`: the session has none yet)
    fn header(&self, session: &str) -> Result<Option<SessionHeader>>;
    /// Creates or changes the session's header
    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader>;
    /// Stores a header as it is (a copy from another store)
    fn put_header(&self, header: &SessionHeader) -> Result<()>;
    /// Headers of the stored sessions, most recently updated first
    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>>;
}

/// Per-session state: next seq and the size of the open segment
struct SessionState {
    next_seq: u64,
    /// Ids of the recent events (the open segment and up to `RECENT_IDS` before it), so a retry
    /// with the same client id is not stored again
    recent_ids: std::collections::VecDeque<String>,
    recent_set: std::collections::HashSet<String>,
    open_bytes: u64,
}

impl SessionState {
    fn remember(&mut self, id: String) {
        if self.recent_set.insert(id.clone()) {
            self.recent_ids.push_back(id);
            while self.recent_ids.len() > RECENT_IDS {
                if let Some(old) = self.recent_ids.pop_front() {
                    self.recent_set.remove(&old);
                }
            }
        }
    }
}

/// The built-in backend: `<root>/sessions/<session>/events*.jsonl[.zst]`, `<root>/blobs/`
pub struct JsonlStore {
    root: PathBuf,
    /// Size at which the open segment is closed (`SEGMENT_BYTES`)
    segment_bytes: u64,
    sessions: Mutex<HashMap<String, Arc<Mutex<Option<SessionState>>>>>,
    /// Parsed logs of hot sessions with the files they were read from (closed segments, open
    /// segment size): appends extend them, and a file changed from outside is read again
    hot: Mutex<Vec<(String, (usize, u64), Arc<ReadLog>)>>,
}

static DEFAULT_STORE: LazyLock<JsonlStore> = LazyLock::new(|| JsonlStore::new(super::memory_root()));

impl JsonlStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root, segment_bytes: SEGMENT_BYTES, sessions: Mutex::new(HashMap::new()), hot: Mutex::new(Vec::new()) }
    }

    /// The store under `<CLUAIZ_HOME>/memory`
    pub fn shared() -> &'static JsonlStore {
        &DEFAULT_STORE
    }

    fn session_dir(&self, session: &str) -> PathBuf {
        self.root.join("sessions").join(super::session_stem(session))
    }

    fn header_path(&self, session: &str) -> PathBuf {
        self.session_dir(session).join("session.json")
    }

    /// A session logged before headers existed: id and times from its log (first and last event)
    fn header_from_log(dir: &std::path::Path) -> Option<SessionHeader> {
        let open = dir.join("events.jsonl");
        let mut closed: Vec<PathBuf> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("events-") && n.ends_with(".jsonl.zst")))
            .collect();
        closed.sort();
        let mut events = match closed.first() {
            Some(first) => Self::read_file(first, true, None).ok()?,
            None => Self::read_file(&open, false, None).ok()?,
        };
        let first = events.first()?.clone();
        if !closed.is_empty() {
            let tail = Self::read_file(&open, false, None).ok()?;
            events = if tail.is_empty() { Self::read_file(closed.last()?, true, None).ok()? } else { tail };
        }
        let last = events.last()?;
        Some(SessionHeader { id: first.session.clone(), created: first.ts.clone(), updated: last.ts.clone(), last_seq: last.seq, ..Default::default() })
    }

    fn read_header(&self, session: &str) -> Result<Option<SessionHeader>> {
        unreadable::file("session", session, &self.header_path(session))
    }

    /// Writes the header through a temp file, so a crash leaves the old one whole
    fn write_header(&self, session: &str, header: &SessionHeader) -> Result<()> {
        std::fs::create_dir_all(self.session_dir(session))?;
        Ok(super::write_whole(&self.header_path(session), &cluaiz_core::later::saved(|| serde_json::to_vec_pretty(header))?)?)
    }

    /// The newest events of an uncompressed log file with seq below `before`, read backwards in
    /// chunks until `want` of them are found or the file starts: the cost follows the page, not
    /// the size of the file. Returns the events oldest first and whether the file has older ones.
    fn tail_file(path: &std::path::Path, before: Option<u64>, want: usize) -> Result<(Vec<Event>, bool)> {
        use std::io::{Seek, SeekFrom};
        const CHUNK: u64 = 256 * 1024;
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), false)),
            Err(e) => return Err(e.into()),
        };
        let len = file.metadata()?.len();
        let mut end = len;
        let mut carry: Vec<u8> = Vec::new();
        let mut newest_first: Vec<Event> = Vec::new();
        while end > 0 && newest_first.len() < want {
            let start = end.saturating_sub(CHUNK);
            let mut chunk = vec![0u8; (end - start) as usize];
            file.seek(SeekFrom::Start(start))?;
            file.read_exact(&mut chunk)?;
            chunk.extend_from_slice(&carry);
            // The first line of a chunk may be cut: keep it for the next (older) chunk
            let cut = if start > 0 { chunk.iter().position(|b| *b == b'\n').map_or(chunk.len(), |p| p + 1) } else { 0 };
            carry = chunk[..cut].to_vec();
            for line in chunk[cut..].split(|b| *b == b'\n').rev() {
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                if let Ok(event) = serde_json::from_slice::<Event>(line) {
                    if before.is_none_or(|b| event.seq < b) {
                        newest_first.push(event);
                    }
                }
            }
            end = start;
        }
        let more = end > 0 || !carry.iter().all(u8::is_ascii_whitespace) && newest_first.len() >= want;
        newest_first.reverse();
        Ok((newest_first, more))
    }

    /// Events of one log file with seq below `before`
    fn read_file(path: &std::path::Path, compressed: bool, before: Option<u64>) -> Result<Vec<Event>> {
        let mut log = ReadLog::default();
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        if compressed {
            Self::read_lines(BufReader::new(zstd::stream::read::Decoder::new(file)?), &mut log);
        } else {
            Self::read_lines(BufReader::new(file), &mut log);
        }
        if let Some(seq) = before {
            log.events.retain(|e| e.seq < seq);
        }
        Ok(log.events)
    }

    fn open_segment(&self, session: &str) -> PathBuf {
        self.session_dir(session).join("events.jsonl")
    }

    /// Closed segments, oldest first
    fn closed_segments(&self, session: &str) -> Vec<PathBuf> {
        let mut segments: Vec<PathBuf> = std::fs::read_dir(self.session_dir(session))
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("events-") && n.ends_with(".jsonl.zst")))
                    .collect()
            })
            .unwrap_or_default();
        segments.sort();
        segments
    }

    /// What the session's log files look like now: closed segments and the open segment's size
    fn stamp(&self, session: &str) -> (usize, u64) {
        (self.closed_segments(session).len(), std::fs::metadata(self.open_segment(session)).map(|m| m.len()).unwrap_or(0))
    }

    fn lock(&self, session: &str) -> Arc<Mutex<Option<SessionState>>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }

    /// Large string fields go into blobs: `{"blob": "sha256:…", "size": n}`
    fn move_large_fields(&self, session: &str, event: &mut NewEvent) -> Result<()> {
        super::backends::move_large_fields(event, &|bytes| self.put_blob(session, bytes))
    }

    /// Closes the open segment: compressed to the next `events-NNNN.jsonl.zst`
    fn rotate(&self, session: &str) -> Result<()> {
        let open = self.open_segment(session);
        let next = self.closed_segments(session).len() + 1;
        let closed = self.session_dir(session).join(format!("events-{next:04}.jsonl.zst"));
        let input = File::open(&open)?;
        let output = File::create(&closed)?;
        let mut encoder = zstd::stream::write::Encoder::new(output, 3)?;
        std::io::copy(&mut BufReader::new(input), &mut encoder)?;
        encoder.finish()?.sync_all()?;
        std::fs::remove_file(&open)?;
        Ok(())
    }

    fn read_lines(reader: impl BufRead, log: &mut ReadLog) {
        for line in reader.split(b'\n') {
            let Ok(line) = line else {
                log.skipped_lines += 1;
                continue;
            };
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<Event>(&line) {
                Ok(event) => log.events.push(event),
                Err(_) => log.skipped_lines += 1,
            }
        }
    }

    /// Writes events that already have their id and seq (the next seqs of the session, in order)
    fn write_events(&self, session: &str, state: &mut SessionState, events: Vec<Event>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(events);
        }
        std::fs::create_dir_all(self.session_dir(session))?;
        if state.open_bytes >= self.segment_bytes {
            self.rotate(session)?;
            state.open_bytes = 0;
        }
        let mut file = OpenOptions::new().create(true).append(true).open(self.open_segment(session))?;
        // A cut line from a crash must not swallow the next event
        if state.open_bytes > 0 {
            let mut last = [0u8; 1];
            let mut reader = File::open(self.open_segment(session))?;
            use std::io::{Seek, SeekFrom};
            reader.seek(SeekFrom::End(-1))?;
            reader.read_exact(&mut last)?;
            if last[0] != b'\n' {
                file.write_all(b"\n")?;
                state.open_bytes += 1;
            }
        }
        let mut buffer = Vec::new();
        for event in &events {
            serde_json::to_writer(&mut buffer, event)?;
            buffer.push(b'\n');
        }
        let before = (self.closed_segments(session).len(), state.open_bytes);
        file.write_all(&buffer)?;
        file.flush()?;
        state.open_bytes += buffer.len() as u64;
        for event in &events {
            state.next_seq = state.next_seq.max(event.seq + 1);
            state.remember(event.id.clone());
        }
        // A hot log that matched the files before this write gets the new events
        let mut hot = self.hot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = hot.iter().position(|(id, _, _)| id == session) {
            if hot[at].1 == before {
                hot[at].1 = (before.0, state.open_bytes);
                Arc::make_mut(&mut hot[at].2).events.extend(events.iter().cloned());
            } else {
                hot.remove(at);
            }
        }
        Ok(events)
    }

    /// The session's state, read from the end of its log the first time: the open segment, or the
    /// newest closed segment when the open one is empty. The cost does not grow with the session.
    fn state(&self, session: &str, guard: &mut Option<SessionState>) -> Result<()> {
        if guard.is_none() {
            let mut events = Self::tail_file(&self.open_segment(session), None, RECENT_IDS)?.0;
            if events.is_empty() {
                if let Some(last) = self.closed_segments(session).last() {
                    events = Self::read_file(last, true, None)?;
                }
            }
            let open_bytes = std::fs::metadata(self.open_segment(session)).map(|m| m.len()).unwrap_or(0);
            let mut state = SessionState {
                next_seq: events.iter().map(|e| e.seq).max().map_or(1, |s| s + 1),
                recent_ids: Default::default(),
                recent_set: Default::default(),
                open_bytes,
            };
            for event in events {
                state.remember(event.id);
            }
            *guard = Some(state);
        }
        Ok(())
    }
}

impl EventStore for JsonlStore {
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> { self.put_file_record(kind, id, org, body) }
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> { self.file_record(kind, id) }
    fn records(&self, kind: &str) -> Result<Vec<String>> { self.file_records(kind) }
    fn delete_record(&self, kind: &str, id: &str) -> Result<()> { self.delete_file_record(kind, id) }
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        for new in &events {
            if let Some(id) = &new.id {
                anyhow::ensure!(super::events::valid_client_id(id), "An event id is 1 to 128 visible characters without spaces");
            }
        }
        let lock = self.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.state(session, &mut guard)?;
        let state = guard.as_mut().context("session state")?;
        let now = now_rfc3339();
        let mut ready = Vec::with_capacity(events.len());
        let mut batch_ids = std::collections::HashSet::new();
        for mut new in events {
            // A retry of an event already stored is not stored again
            if let Some(id) = &new.id {
                if state.recent_set.contains(id) || !batch_ids.insert(id.clone()) {
                    continue;
                }
            }
            // The kind's own fields cannot overwrite the fields of the event itself
            for reserved in ["v", "id", "session", "seq", "ts", "kind"] {
                if new.data.remove(reserved).is_some() {
                    tracing::warn!("⚠️ [Memory] Field '{}' of a '{}' event dropped (reserved)", reserved, new.kind);
                }
            }
            self.move_large_fields(session, &mut new)?;
            ready.push(Event {
                v: EVENT_VERSION,
                id: new.event_id(),
                session: session.to_string(),
                seq: state.next_seq + ready.len() as u64,
                ts: new.ts.unwrap_or_else(|| now.clone()),
                kind: new.kind,
                data: new.data,
            });
        }
        self.write_events(session, state, ready)
    }

    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        let lock = self.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.state(session, &mut guard)?;
        let state = guard.as_mut().context("session state")?;
        let fresh = fresh_events(session, state.next_seq, events)?;
        Ok(self.write_events(session, state, fresh)?.len())
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        let lock = self.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.state(session, &mut guard)?;
        Ok(guard.as_ref().map_or(0, |s| s.next_seq - 1))
    }

    fn sync(&self, session: &str) -> Result<()> {
        let lock = self.lock(session);
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        match OpenOptions::new().append(true).open(self.open_segment(session)) {
            Ok(file) => file.sync_all()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        }
        // The header follows the log once per turn, not on every append
        let last_seq = guard.as_ref().map_or(0, |s| s.next_seq.saturating_sub(1));
        let mut header = match self.read_header(session) {
            Ok(header) => header.unwrap_or_else(|| SessionHeader { id: session.to_string(), created: now_rfc3339(), ..Default::default() }),
            // The events are on disk; a header that cannot be read stays as it is
            Err(_) => return Ok(()),
        };
        if last_seq > header.last_seq {
            header.last_seq = last_seq;
            header.updated = now_rfc3339();
            self.write_header(session, &header)?;
        }
        Ok(())
    }

    fn read(&self, session: &str) -> Result<ReadLog> {
        let mut log = ReadLog::default();
        for segment in self.closed_segments(session) {
            let decoder = zstd::stream::read::Decoder::new(File::open(&segment)?)?;
            Self::read_lines(BufReader::new(decoder), &mut log);
        }
        match File::open(self.open_segment(session)) {
            Ok(file) => Self::read_lines(BufReader::new(file), &mut log),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        if log.skipped_lines > 0 {
            tracing::warn!("⚠️ [Memory] Session {}: {} unreadable event lines skipped", session, log.skipped_lines);
            unreadable::name("session_events", session);
        } else {
            unreadable::forget("session_events", session);
        }
        Ok(log)
    }

    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        // Under the session's lock, so no append runs between the stamp and the read
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let stamp = self.stamp(session);
        let mut hot = self.hot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = hot.iter().position(|(id, _, _)| id == session) {
            let entry = hot.remove(at);
            if entry.1 == stamp {
                let log = Arc::clone(&entry.2);
                hot.push(entry);
                return Ok(log);
            }
        }
        drop(hot);
        let log = Arc::new(self.read(session)?);
        let mut hot = self.hot.lock().unwrap_or_else(|e| e.into_inner());
        hot.push((session.to_string(), stamp, Arc::clone(&log)));
        if hot.len() > HOT_LOGS {
            hot.remove(0);
        }
        Ok(log)
    }

    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        let hex = format!("{:x}", Sha256::digest(bytes));
        let path = self.session_dir(session).join("blobs").join(&hex);
        if !path.exists() {
            std::fs::create_dir_all(path.parent().context("blob folder")?)?;
            let temp = path.with_extension("part");
            std::fs::write(&temp, bytes)?;
            std::fs::rename(&temp, &path)?;
        }
        Ok(format!("sha256:{hex}"))
    }

    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        let hex = reference.strip_prefix("sha256:").context("not a blob reference")?;
        anyhow::ensure!(hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()), "not a blob reference");
        Ok(std::fs::read(self.session_dir(session).join("blobs").join(hex))?)
    }

    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        let lock = self.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut report = DeleteReport::default();
        let mut files: Vec<PathBuf> = self.closed_segments(session);
        files.push(self.open_segment(session));
        files.push(self.header_path(session));
        for file in files {
            if let Ok(meta) = std::fs::metadata(&file) {
                std::fs::remove_file(&file)?;
                report.files += 1;
                report.bytes += meta.len();
            }
        }
        *guard = None;
        self.hot.lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, _, _)| id != session);
        Ok(report)
    }

    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        let lock = self.lock(session);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        // The open segment from its end, then closed segments newest first; stop once the page is
        // full, so the cost follows the page and its distance from the end, not the session's length
        let (mut events, open_more) = Self::tail_file(&self.open_segment(session), before_seq, limit + 1)?;
        let closed = self.closed_segments(session);
        if events.len() > limit {
            let start = events.len() - limit;
            return Ok(Page { events: events.split_off(start), more: true });
        }
        let _ = open_more;
        for (at, segment) in closed.iter().enumerate().rev() {
            let mut older = Self::read_file(segment, true, before_seq)?;
            older.extend(events);
            events = older;
            if events.len() > limit {
                let start = events.len() - limit;
                return Ok(Page { events: events.split_off(start), more: true });
            }
            if at == 0 {
                break;
            }
        }
        Ok(Page { events, more: false })
    }

    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        self.read_header(session)
    }

    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        let lock = self.lock(session);
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_rfc3339();
        let mut header = self.read_header(session)?
            .unwrap_or_else(|| SessionHeader { id: session.to_string(), created: now.clone(), ..Default::default() });
        change.apply(&mut header);
        if self.session_dir(session).exists() {
            self.state(session, &mut guard)?;
        }
        header.last_seq = header.last_seq.max(guard.as_ref().map_or(0, |s| s.next_seq.saturating_sub(1)));
        header.updated = now;
        self.write_header(session, &header)?;
        Ok(header)
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        let lock = self.lock(&header.id);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.write_header(&header.id, header)
    }

    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        headers::list(&self.root, filter)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn temp_store() -> (JsonlStore, PathBuf) {
        let root = std::env::temp_dir().join(format!("cluaiz-memory-test-{}", uuid::Uuid::new_v4().simple()));
        (JsonlStore::new(root.clone()), root)
    }

    fn message(role: &str, text: &str) -> NewEvent {
        NewEvent::new("message", json!({ "role": role, "text": text }))
    }

    /// The contract every backend must meet
    pub(crate) fn conformance(store: &dyn EventStore) {
        let session = "conformance-session";
        let first = store.append(session, vec![message("user", "hi"), message("assistant", "hello")]).unwrap();
        assert_eq!(first.iter().map(|e| e.seq).collect::<Vec<_>>(), [1, 2]);
        assert_ne!(first[0].id, first[1].id);
        let more = store.append(session, vec![message("user", "again")]).unwrap();
        assert_eq!(more[0].seq, 3);
        store.sync(session).unwrap();
        let log = store.read(session).unwrap();
        assert_eq!(log.events.len(), 3);
        // A shared read sees the same events, and later appends too
        assert_eq!(store.read_shared(session).unwrap().events.len(), 3);
        store.append(session, vec![message("assistant", "ok")]).unwrap();
        let shared = store.read_shared(session).unwrap();
        assert_eq!(shared.events.len(), 4);
        assert_eq!(shared.events[3].seq, 4);
        assert_eq!(store.read(session).unwrap().events, shared.events);
        assert_eq!(log.events[2].str("text"), Some("again"));
        assert_eq!(log.skipped_lines, 0);
        // Large fields become blobs and come back whole
        let big = "x".repeat(BLOB_BYTES + 1);
        let stored = store.append(session, vec![NewEvent::new("tool_result", json!({ "result": big }))]).unwrap();
        let reference = stored[0].data["result"]["blob"].as_str().unwrap().to_string();
        assert_eq!(store.get_blob(session, &reference).unwrap(), big.as_bytes());
        assert!(store.get_blob(session, "sha256:../../etc").is_err());
        // Other sessions are apart; deleting removes the log
        assert!(store.read("other-session").unwrap().events.is_empty());
        assert!(store.delete_session(session).unwrap().files >= 1);
        assert!(store.read(session).unwrap().events.is_empty());
        assert_eq!(store.append(session, vec![message("user", "new")]).unwrap()[0].seq, 1);
        store.delete_session(session).unwrap();

        // Pages come from the end, oldest first within a page
        let paged = "conformance-paged";
        store.append(paged, (1..=10).map(|n| message("user", &n.to_string())).collect()).unwrap();
        let last = store.read_page(paged, None, 3).unwrap();
        assert_eq!(last.events.iter().map(|e| e.seq).collect::<Vec<_>>(), [8, 9, 10]);
        assert!(last.more);
        let before = store.read_page(paged, Some(8), 3).unwrap();
        assert_eq!(before.events.iter().map(|e| e.seq).collect::<Vec<_>>(), [5, 6, 7]);
        let first = store.read_page(paged, Some(3), 5).unwrap();
        assert_eq!((first.events.len(), first.more), (2, false));
        assert!(store.read_page("no-such-session", None, 5).unwrap().events.is_empty());

        // Headers: set, read, filtered list, removed with the session
        let header = store
            .set_header(paged, HeaderChange { title: Some(Some("Report".into())), project_id: Some(Some("office-report".into())), app: Some(Some(json!({ "pinned": true }))), ..Default::default() })
            .unwrap();
        assert_eq!((header.id.as_str(), header.last_seq), (paged, 10));
        store.set_header("conformance-other", HeaderChange { title: Some(Some("Other".into())), ..Default::default() }).unwrap();
        let in_project = store.list_sessions(&SessionFilter { project_id: Some("office-report".into()), ..Default::default() }).unwrap();
        assert_eq!(in_project.iter().map(|h| h.id.as_str()).collect::<Vec<_>>(), [paged]);
        assert_eq!(store.list_sessions(&SessionFilter::default()).unwrap().len(), 2);
        // Parent and kind: an automation's sessions apart from plain chats (no kind is `chat`)
        let (auto, run, chat) = ("conformance-auto", "conformance-auto/runs/r1", "conformance-auto/agents/c1");
        store.set_header(auto, HeaderChange { kind: Some(Some("automation".into())), ..Default::default() }).unwrap();
        for (id, kind) in [(run, "run"), (chat, "chat")] {
            store.set_header(id, HeaderChange { kind: Some(Some(kind.into())), parent: Some(Some(auto.into())), automation: Some(Some("daily".into())), ..Default::default() }).unwrap();
        }
        let ids = |filter: SessionFilter| {
            let mut ids: Vec<String> = store.list_sessions(&filter).unwrap().into_iter().map(|h| h.id).collect();
            ids.sort();
            ids
        };
        let of_auto = SessionFilter { parent: Some(auto.into()), ..Default::default() };
        assert_eq!(ids(of_auto.clone()), [chat, run]);
        assert_eq!(ids(SessionFilter { kinds: vec!["run".into()], ..of_auto.clone() }), [run]);
        assert_eq!(ids(SessionFilter { kinds: vec!["chat".into()], ..Default::default() }), [chat, "conformance-other", paged]);
        assert_eq!(ids(SessionFilter { kinds: vec!["automation".into(), "run".into()], ..Default::default() }), [auto, run]);
        assert!(ids(SessionFilter { parent: Some("conformance-none".into()), ..Default::default() }).is_empty());
        assert!(ids(SessionFilter { project_id: Some("office-report".into()), ..of_auto }).is_empty());
        let row = store.list_sessions(&SessionFilter { kinds: vec!["run".into()], ..Default::default() }).unwrap().remove(0);
        assert_eq!((row.parent.as_deref(), row.automation.as_deref()), (Some(auto), Some("daily")));
        for id in [run, chat, auto] {
            store.delete_session(id).unwrap();
        }
        let cleared = store.set_header(paged, HeaderChange { project_id: Some(None), ..Default::default() }).unwrap();
        assert_eq!((cleared.title.as_deref(), cleared.project_id, cleared.app), (Some("Report"), None, Some(json!({ "pinned": true }))));
        store.delete_session(paged).unwrap();
        store.delete_session("conformance-other").unwrap();
        assert!(store.header(paged).unwrap().is_none());
        assert!(store.list_sessions(&SessionFilter::default()).unwrap().is_empty());

        // A retry with the same client id is stored once; a bad id is refused
        let retry = "conformance-retry";
        let sent = store.append(retry, vec![message("user", "hi").with_id("msg-1")]).unwrap();
        assert_eq!((sent[0].id.as_str(), sent[0].seq), ("msg-1", 1));
        let again = store.append(retry, vec![message("user", "hi").with_id("msg-1"), message("assistant", "hello").with_id("msg-2")]).unwrap();
        assert_eq!(again.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["msg-2"]);
        assert_eq!(again[0].seq, 2);
        assert!(store.append(retry, vec![message("user", "x").with_id("has space")]).is_err());
        assert_eq!(store.last_seq(retry).unwrap(), 2);

        // A copy into another session keeps ids and seqs; sending it twice adds nothing; a gap is refused
        let events = store.read(retry).unwrap().events;
        let copy = "conformance-copy";
        assert_eq!(store.put_events(copy, events.clone()).unwrap(), 2);
        assert_eq!(store.put_events(copy, events.clone()).unwrap(), 0);
        let copied = store.read(copy).unwrap().events;
        assert_eq!(copied.iter().map(|e| (e.id.as_str(), e.seq, e.session.as_str())).collect::<Vec<_>>(), [("msg-1", 1, copy), ("msg-2", 2, copy)]);
        let mut gap = events[1].clone();
        gap.seq = 9;
        assert!(store.put_events(copy, vec![gap]).is_err());
        assert_eq!(store.append(copy, vec![message("user", "next")]).unwrap()[0].seq, 3);
        store.delete_session(retry).unwrap();
        store.delete_session(copy).unwrap();
    }

    #[test]
    fn test_jsonl_store_conformance() {
        let (store, root) = temp_store();
        conformance(&store);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_reserved_fields_cannot_overwrite_the_event() {
        let (store, root) = temp_store();
        let written = store.append("c", vec![NewEvent::new("card_enrichment", json!({ "kind": "cold", "seq": 99, "title": "x" }))]).unwrap();
        assert_eq!((written[0].kind.as_str(), written[0].seq), ("card_enrichment", 1));
        let log = store.read("c").unwrap();
        assert_eq!(log.events[0].kind, "card_enrichment");
        assert_eq!(log.events[0].str("title"), Some("x"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_a_line_cut_by_a_crash_is_skipped_and_reported() {
        let (store, root) = temp_store();
        store.append("c", vec![message("user", "one"), message("assistant", "two")]).unwrap();
        // Power cut during the next append: half a line on disk
        let path = store.open_segment("c");
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(br#"{"v":1,"id":"ev_x","session":"c","seq":3,"ts":"2026-10-24T00:00:00Z","kind":"mess"#).unwrap();
        drop(file);
        let fresh = JsonlStore::new(root.clone());
        let log = fresh.read("c").unwrap();
        assert_eq!((log.events.len(), log.skipped_lines), (2, 1));
        // The next append starts on a new line and continues the sequence
        let next = fresh.append("c", vec![message("user", "three")]).unwrap();
        assert_eq!(next[0].seq, 3);
        let log = fresh.read("c").unwrap();
        assert_eq!((log.events.len(), log.skipped_lines), (3, 1));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_full_segments_are_compressed_and_still_read() {
        let (mut store, root) = temp_store();
        store.segment_bytes = 64 * 1024;
        let text = "y".repeat(4000);
        let appended = 40;
        for _ in 0..appended {
            store.append("c", vec![message("user", &text)]).unwrap();
        }
        assert_eq!(store.closed_segments("c").len(), 2);
        let log = store.read("c").unwrap();
        assert_eq!(log.events.len(), appended);
        assert_eq!(log.events.last().unwrap().seq, appended as u64);
        // Pages cross segment borders without gaps
        let mut seen = Vec::new();
        let mut before = None;
        loop {
            let page = store.read_page("c", before, 7).unwrap();
            before = page.events.first().map(|e| e.seq);
            seen.splice(0..0, page.events.iter().map(|e| e.seq));
            if !page.more {
                break;
            }
        }
        assert_eq!(seen, (1..=appended as u64).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_a_retry_after_a_restart_is_stored_once() {
        let (store, root) = temp_store();
        store.append("c", vec![message("user", "one").with_id("m1")]).unwrap();
        let fresh = JsonlStore::new(root.clone());
        assert!(fresh.append("c", vec![message("user", "one").with_id("m1")]).unwrap().is_empty());
        assert_eq!(fresh.read("c").unwrap().events.len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn test_sync_keeps_the_header_current() {
        let (store, root) = temp_store();
        store.append("c", vec![message("user", "one")]).unwrap();
        store.sync("c").unwrap();
        let header = store.header("c").unwrap().unwrap();
        assert_eq!((header.id.as_str(), header.last_seq), ("c", 1));
        store.append("c", vec![message("assistant", "two")]).unwrap();
        store.sync("c").unwrap();
        assert_eq!(store.header("c").unwrap().unwrap().last_seq, 2);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod scale {
    use super::*;
    use serde_json::json;

    /// A session of 1,000,000 events: appending and opening the last page cost about the same at the
    /// start and at the end. Run: cargo test -p cluaiz-agents --lib memory::store::scale -- --ignored --nocapture
    #[test]
    #[ignore]
    fn test_a_million_events_open_and_append_stay_flat() {
        let root = std::env::temp_dir().join(format!("cluaiz-scale-test-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        let message = |i: usize| NewEvent::new("message", json!({ "role": "user", "text": format!("message number {i} with some words in it") }));
        let measure = |store: &JsonlStore, label: &str| {
            let t = std::time::Instant::now();
            let page = store.read_page("big", None, 50).unwrap();
            let open_ms = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            store.append("big", vec![NewEvent::new("message", json!({ "role": "user", "text": "one more" }))]).unwrap();
            let append_ms = t.elapsed().as_secs_f64() * 1000.0;
            // A fresh store (an Engine restart): the first append reads only the end of the log
            let fresh = JsonlStore::new(root.clone());
            let t = std::time::Instant::now();
            fresh.append("big", vec![NewEvent::new("message", json!({ "role": "user", "text": "after restart" }))]).unwrap();
            let restart_ms = t.elapsed().as_secs_f64() * 1000.0;
            eprintln!("{label}: last page {} events in {open_ms:.1} ms, append {append_ms:.2} ms, first append after restart {restart_ms:.1} ms", page.events.len());
            (open_ms, restart_ms)
        };
        store.append("big", (0..1000).map(message).collect()).unwrap();
        let small = measure(&store, "1,000 events");
        let mut n = 1000;
        while n < 1_000_000 {
            store.append("big", (n..n + 10_000).map(message).collect()).unwrap();
            n += 10_000;
        }
        let big = measure(&JsonlStore::new(root.clone()), "1,000,000 events");
        assert!(JsonlStore::new(root.clone()).last_seq("big").unwrap() > 1_000_000);
        // Flat: the cost at 1,000,000 stays within a small bound of the cost at 1,000
        assert!(big.0 < small.0 * 5.0 + 50.0 && big.1 < small.1 * 5.0 + 50.0, "open {:.1} ms, restart append {:.1} ms", big.0, big.1);
        let _ = small;
        let _ = std::fs::remove_dir_all(root);
    }
}
