//! A remote store that is connected on first use instead of when the Engine opens it, and connected
//! again after a failure, at most once per `down_for_seconds`. Before, a database that was down when
//! the Engine started could not be opened at all: there was no outbox in front of it, so every call
//! waited `connect_timeout_seconds` and every write was refused (run 102). Now the outbox sits in front
//! of this store from the start, queues writes while it cannot connect, and sends them once it can.

use crate::memory::events::{Event, NewEvent};
use crate::memory::store::{DeleteReport, EventStore, HeaderChange, Page, ReadLog, SessionFilter, SessionHeader};
use anyhow::Result;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Open = Box<dyn Fn() -> Result<Arc<dyn EventStore>> + Send + Sync>;

pub struct Lazy {
    name: String,
    open: Open,
    down_for: Duration,
    state: Mutex<(Option<Arc<dyn EventStore>>, Option<Instant>)>,
}

impl Lazy {
    pub fn new(name: &str, down_for: Duration, open: Open) -> Self {
        Self { name: name.to_string(), open, down_for, state: Mutex::new((None, None)) }
    }

    /// The connected store, connecting now unless a try failed less than `down_for` ago
    fn store(&self) -> Result<Arc<dyn EventStore>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(store) = &state.0 {
            return Ok(store.clone());
        }
        if state.1.is_some_and(|retry| Instant::now() < retry) {
            anyhow::bail!("The store '{}' is not reachable now (it will be tried again)", self.name);
        }
        match (self.open)() {
            Ok(store) => {
                state.0 = Some(store.clone());
                state.1 = None;
                Ok(store)
            }
            Err(e) => {
                state.1 = Some(Instant::now() + self.down_for);
                Err(e.context(format!("The store '{}' is not reachable", self.name)))
            }
        }
    }
}

impl EventStore for Lazy {
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> { self.store()?.put_record(kind, id, org, body) }
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> { self.store()?.record(kind, id) }
    fn records(&self, kind: &str) -> Result<Vec<String>> { self.store()?.records(kind) }
    fn delete_record(&self, kind: &str, id: &str) -> Result<()> { self.store()?.delete_record(kind, id) }

    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        self.store()?.append(session, events)
    }
    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        self.store()?.put_events(session, events)
    }
    fn last_seq(&self, session: &str) -> Result<u64> {
        self.store()?.last_seq(session)
    }
    fn sync(&self, session: &str) -> Result<()> {
        self.store()?.sync(session)
    }
    fn read(&self, session: &str) -> Result<ReadLog> {
        self.store()?.read(session)
    }
    fn vector_search(&self, query: &crate::memory::embeddings::VectorQuery) -> Result<Option<Vec<crate::memory::embeddings::Hit>>> {
        self.store()?.vector_search(query)
    }
    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        self.store()?.read_shared(session)
    }
    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        self.store()?.put_blob(session, bytes)
    }
    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        self.store()?.get_blob(session, reference)
    }
    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        self.store()?.delete_session(session)
    }
    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.store()?.read_page(session, before_seq, limit)
    }
    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        self.store()?.header(session)
    }
    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        self.store()?.set_header(session, change)
    }
    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.store()?.put_header(header)
    }
    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        self.store()?.list_sessions(filter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::{tests::RamBackend, Generic};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn test_connects_on_first_use_and_retries_after_down_for() {
        let up = Arc::new(AtomicBool::new(false));
        let tries = Arc::new(AtomicUsize::new(0));
        let (u, t) = (up.clone(), tries.clone());
        let lazy = Lazy::new("pg", Duration::from_millis(200), Box::new(move || {
            t.fetch_add(1, Ordering::SeqCst);
            anyhow::ensure!(u.load(Ordering::SeqCst), "down");
            Ok(Arc::new(Generic::new(RamBackend::default())) as Arc<dyn EventStore>)
        }));
        assert!(lazy.last_seq("c").is_err());
        assert!(lazy.last_seq("c").is_err());
        assert_eq!(tries.load(Ordering::SeqCst), 1, "a second call within down_for does not try again");
        up.store(true, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(lazy.last_seq("c").unwrap(), 0);
        assert_eq!(tries.load(Ordering::SeqCst), 2);
        lazy.last_seq("c").unwrap();
        assert_eq!(tries.load(Ordering::SeqCst), 2, "connected once, kept");
    }
}
