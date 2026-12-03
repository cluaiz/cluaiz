//! `remote_cache`: a session whose home is a remote store (behind its outbox) keeps a local copy in
//! the files store while it is in use, so reading it never waits for the network. Every write goes
//! to the remote store first and then to the copy, with the same ids and seqs. A session not used
//! for `cache_idle_seconds` (a setting, 1800 by default) is closed: once the remote store has every
//! event of it, the local copy is removed. Opening it again fills the copy from the remote store.
//!
//! The remote store stays the only source of truth: the copy is rebuilt from it at any time, and a
//! copy is never removed while events of it are still waiting in the outbox.

use crate::memory::events::{Event, NewEvent};
use crate::memory::store::{DeleteReport, EventStore, HeaderChange, Page, ReadLog, SessionFilter, SessionHeader};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// How long a session stays in the local copy after its last use, unless the rule says otherwise
pub const DEFAULT_IDLE_SECONDS: u32 = 1800;

struct Shared {
    /// The remote store as the chain writes to it (its outbox)
    remote: Arc<dyn EventStore>,
    /// The remote store itself: what it already holds decides when a copy may go
    raw: Arc<dyn EventStore>,
    local: Arc<dyn EventStore>,
    idle: Duration,
    /// Sessions with a local copy, and when each was last used
    open: Mutex<HashMap<String, Instant>>,
}

pub struct Cached {
    shared: Arc<Shared>,
}

impl Cached {
    pub fn new(remote: Arc<dyn EventStore>, raw: Arc<dyn EventStore>, local: Arc<dyn EventStore>, idle_seconds: u32) -> Self {
        let idle = Duration::from_secs(idle_seconds.max(1) as u64);
        let shared = Arc::new(Shared { remote, raw, local, idle, open: Mutex::new(HashMap::new()) });
        let weak = Arc::downgrade(&shared);
        let every = (idle / 4).clamp(Duration::from_millis(500), Duration::from_secs(60));
        std::thread::Builder::new().name("cluaiz-cache".into()).spawn(move || closer(weak, every)).expect("cache thread");
        Self { shared }
    }

    /// Closes idle sessions now (tests, and a status page's "free space")
    pub fn close_idle(&self) -> usize {
        self.shared.close_idle()
    }
}

impl Shared {
    fn touch(&self, session: &str) {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).insert(session.to_string(), Instant::now());
    }

    /// The local copy, filled from the remote store when the session has none here
    fn open_copy(&self, session: &str) -> Result<()> {
        let known = self.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(session);
        if !known && self.local.header(session)?.is_none() && self.local.last_seq(session)? == 0 {
            let log = self.remote.read(session)?;
            if !log.events.is_empty() {
                self.local.put_events(session, log.events)?;
            }
            if let Some(header) = self.remote.header(session)? {
                self.local.put_header(&header)?;
            }
        }
        self.touch(session);
        Ok(())
    }

    fn close_idle(&self) -> usize {
        let idle: Vec<String> = self.open.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, at)| at.elapsed() >= self.idle).map(|(s, _)| s.clone()).collect();
        let mut closed = 0;
        for session in idle {
            // Only when the remote store already has every event of the copy
            let here = self.local.last_seq(&session).unwrap_or(u64::MAX);
            match self.raw.last_seq(&session) {
                Ok(there) if there >= here => {}
                _ => continue,
            }
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            if open.get(&session).is_some_and(|at| at.elapsed() < self.idle) {
                continue;
            }
            if self.local.delete_session(&session).is_ok() {
                let _ = std::fs::remove_dir_all(cluaiz_core::EnvironmentManager::current().session_dir(&session));
                open.remove(&session);
                closed += 1;
            }
        }
        closed
    }
}

fn closer(shared: Weak<Shared>, every: Duration) {
    loop {
        std::thread::sleep(every);
        let Some(shared) = shared.upgrade() else { return };
        let closed = shared.close_idle();
        if closed > 0 {
            tracing::info!("🗂️ [Memory] {} idle session(s) synced and removed from this machine", closed);
        }
    }
}

impl EventStore for Cached {
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        let s = &self.shared;
        s.open_copy(session)?;
        let written = s.remote.append(session, events)?;
        s.local.put_events(session, written.clone())?;
        Ok(written)
    }

    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        let s = &self.shared;
        s.open_copy(session)?;
        let added = s.remote.put_events(session, events.clone())?;
        s.local.put_events(session, events)?;
        Ok(added)
    }

    fn last_seq(&self, session: &str) -> Result<u64> {
        self.shared.remote.last_seq(session)
    }

    fn sync(&self, session: &str) -> Result<()> {
        self.shared.remote.sync(session)?;
        self.shared.local.sync(session)
    }

    fn read(&self, session: &str) -> Result<ReadLog> {
        self.shared.open_copy(session)?;
        self.shared.local.read(session)
    }

    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        self.shared.open_copy(session)?;
        self.shared.local.read_shared(session)
    }

    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.shared.open_copy(session)?;
        self.shared.local.read_page(session, before_seq, limit)
    }

    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        self.shared.remote.put_blob(session, bytes)
    }

    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        self.shared.remote.get_blob(session, reference)
    }

    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        let s = &self.shared;
        let report = s.remote.delete_session(session)?;
        let _ = s.local.delete_session(session);
        s.open.lock().unwrap_or_else(|e| e.into_inner()).remove(session);
        Ok(report)
    }

    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        let s = &self.shared;
        let known = s.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(session);
        match known {
            true => s.local.header(session),
            false => s.remote.header(session),
        }
    }

    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        let s = &self.shared;
        let header = s.remote.set_header(session, change)?;
        if s.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(session) {
            s.local.put_header(&header)?;
        }
        Ok(header)
    }

    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        let s = &self.shared;
        s.remote.put_header(header)?;
        if s.open.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&header.id) {
            s.local.put_header(header)?;
        }
        Ok(())
    }

    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        self.shared.remote.list_sessions(filter)
    }
}
