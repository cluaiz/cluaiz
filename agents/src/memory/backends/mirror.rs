//! One session in several stores: the primary takes every write and answers every read; each replica
//! gets the new events in order from a background sender. A replica's own last seq is its cursor,
//! so nothing else has to be saved: a replica that was down only falls behind and catches up when
//! it is back, and the unique event ids make a repeat harmless.

use super::{blob_refs, copy_session};
use crate::memory::events::{Event, NewEvent};
use crate::memory::store::{SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, Page, ReadLog};
use anyhow::Result;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

/// How often every session is compared with every replica (catch-up after a replica was down)
const FULL_PASS: Duration = Duration::from_secs(300);
/// How soon a failed replica is tried again
const RETRY: Duration = Duration::from_secs(15);

/// Where one replica stands
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct ReplicaStatus {
    pub name: String,
    pub last_synced: Option<String>,
    pub last_error: Option<String>,
    /// Sessions and events the replica was missing at the last check
    pub sessions_behind: usize,
    pub events_behind: u64,
}

struct Shared {
    primary: Arc<dyn EventStore>,
    replicas: Vec<(String, Arc<dyn EventStore>)>,
    queue: Mutex<(HashSet<String>, bool)>,
    wake: Condvar,
    status: Mutex<BTreeMap<String, ReplicaStatus>>,
}

pub struct Mirror {
    shared: Arc<Shared>,
}

impl Mirror {
    pub fn new(primary: Arc<dyn EventStore>, replicas: Vec<(String, Arc<dyn EventStore>)>) -> Self {
        let status = replicas.iter().map(|(name, _)| (name.clone(), ReplicaStatus { name: name.clone(), ..Default::default() })).collect();
        let shared = Arc::new(Shared { primary, replicas, queue: Mutex::new((HashSet::new(), true)), wake: Condvar::new(), status: Mutex::new(status) });
        let weak = Arc::downgrade(&shared);
        std::thread::Builder::new().name("cluaiz-mirror".into()).spawn(move || sender(weak)).expect("mirror thread");
        Self { shared }
    }

    pub fn status(&self) -> Vec<ReplicaStatus> {
        self.shared.status.lock().unwrap().values().cloned().collect()
    }

    /// Brings every replica up to date now and waits (tests, and the status page's "sync now")
    pub fn sync_now(&self) {
        self.shared.full_pass();
    }

    fn queue(&self, session: &str) {
        self.shared.queue.lock().unwrap().0.insert(session.to_string());
        self.shared.wake.notify_one();
    }
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

impl Shared {
    /// Sends one session to one replica: the events after the replica's last seq (read from the end
    /// of the primary, so the cost follows what is missing), their blobs, and the header
    fn send(&self, replica: &dyn EventStore, session: &str) -> Result<u64> {
        let have = replica.last_seq(session)?;
        let last = self.primary.last_seq(session)?;
        if have >= last {
            if let Some(header) = self.primary.header(session)? {
                if replica.header(session)?.as_ref() != Some(&header) {
                    replica.put_header(&header)?;
                }
            }
            return Ok(0);
        }
        if have == 0 {
            return Ok(copy_session(&*self.primary, replica, session)? as u64);
        }
        let events: Vec<Event> = self.primary.read_page(session, None, (last - have) as usize)?.events.into_iter().filter(|e| e.seq > have).collect();
        for event in &events {
            for reference in blob_refs(event) {
                if replica.get_blob(session, &reference).is_err() {
                    replica.put_blob(session, &self.primary.get_blob(session, &reference)?)?;
                }
            }
        }
        let added = replica.put_events(session, events)? as u64;
        if let Some(header) = self.primary.header(session)? {
            replica.put_header(&header)?;
        }
        Ok(added)
    }

    fn send_sessions(&self, sessions: &[String]) -> bool {
        let mut all_ok = true;
        for (name, replica) in &self.replicas {
            let (mut behind_sessions, mut behind_events, mut error) = (0, 0, None);
            for session in sessions {
                match self.send(&**replica, session) {
                    Ok(_) => {}
                    Err(e) => {
                        behind_sessions += 1;
                        let missing = self.primary.last_seq(session).unwrap_or(0).saturating_sub(replica.last_seq(session).unwrap_or(0));
                        behind_events += missing;
                        error = Some(format!("{e:#}"));
                    }
                }
            }
            let mut status = self.status.lock().unwrap();
            let entry = status.entry(name.clone()).or_default();
            if let Some(e) = error {
                all_ok = false;
                entry.last_error = Some(e);
                entry.sessions_behind = behind_sessions;
                entry.events_behind = behind_events;
            } else {
                entry.last_error = None;
                entry.last_synced = Some(now_rfc3339());
                entry.sessions_behind = 0;
                entry.events_behind = 0;
            }
        }
        all_ok
    }

    fn full_pass(&self) -> bool {
        let sessions: Vec<String> = self.primary.list_sessions(&SessionFilter::default()).map(|h| h.into_iter().map(|h| h.id).collect()).unwrap_or_default();
        self.send_sessions(&sessions)
    }
}

fn sender(shared: Weak<Shared>) {
    let mut next_full = Instant::now();
    let mut failed: HashSet<String> = HashSet::new();
    loop {
        let Some(strong) = shared.upgrade() else { return };
        let (sessions, full) = {
            let mut queue = strong.queue.lock().unwrap();
            if queue.0.is_empty() && !queue.1 && failed.is_empty() {
                let wait = next_full.saturating_duration_since(Instant::now()).min(RETRY);
                queue = strong.wake.wait_timeout(queue, wait).unwrap().0;
            }
            let sessions: HashSet<String> = std::mem::take(&mut queue.0);
            let full = std::mem::take(&mut queue.1) || Instant::now() >= next_full;
            (sessions, full)
        };
        if full {
            next_full = Instant::now() + FULL_PASS;
            if strong.full_pass() {
                failed.clear();
            }
        } else {
            let mut list: Vec<String> = sessions.into_iter().chain(failed.drain()).collect();
            list.sort();
            list.dedup();
            if !list.is_empty() && !strong.send_sessions(&list) {
                failed.extend(list);
                drop(strong);
                std::thread::sleep(RETRY.min(Duration::from_secs(1)));
                continue;
            }
        }
        drop(strong);
    }
}

impl EventStore for Mirror {
    fn append(&self, session: &str, events: Vec<NewEvent>) -> Result<Vec<Event>> {
        let written = self.shared.primary.append(session, events)?;
        if !written.is_empty() {
            self.queue(session);
        }
        Ok(written)
    }
    fn put_events(&self, session: &str, events: Vec<Event>) -> Result<usize> {
        let added = self.shared.primary.put_events(session, events)?;
        self.queue(session);
        Ok(added)
    }
    fn last_seq(&self, session: &str) -> Result<u64> {
        self.shared.primary.last_seq(session)
    }
    fn sync(&self, session: &str) -> Result<()> {
        self.shared.primary.sync(session)?;
        self.queue(session);
        Ok(())
    }
    fn read(&self, session: &str) -> Result<ReadLog> {
        self.shared.primary.read(session)
    }
    fn vector_search(&self, query: &crate::memory::embeddings::VectorQuery) -> Result<Option<Vec<crate::memory::embeddings::Hit>>> {
        self.shared.primary.vector_search(query)
    }
    fn read_shared(&self, session: &str) -> Result<Arc<ReadLog>> {
        self.shared.primary.read_shared(session)
    }
    fn read_page(&self, session: &str, before_seq: Option<u64>, limit: usize) -> Result<Page> {
        self.shared.primary.read_page(session, before_seq, limit)
    }
    fn put_blob(&self, session: &str, bytes: &[u8]) -> Result<String> {
        self.shared.primary.put_blob(session, bytes)
    }
    fn get_blob(&self, session: &str, reference: &str) -> Result<Vec<u8>> {
        self.shared.primary.get_blob(session, reference)
    }
    fn delete_session(&self, session: &str) -> Result<DeleteReport> {
        let report = self.shared.primary.delete_session(session)?;
        for (name, replica) in &self.shared.replicas {
            if let Err(e) = replica.delete_session(session) {
                tracing::warn!("⚠️ [Memory] Session {} not deleted from replica {}: {:#}", session, name, e);
            }
        }
        Ok(report)
    }
    fn header(&self, session: &str) -> Result<Option<SessionHeader>> {
        self.shared.primary.header(session)
    }
    fn set_header(&self, session: &str, change: HeaderChange) -> Result<SessionHeader> {
        let header = self.shared.primary.set_header(session, change)?;
        self.queue(session);
        Ok(header)
    }
    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.shared.primary.put_header(header)?;
        self.queue(&header.id);
        Ok(())
    }
    fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
        self.shared.primary.list_sessions(filter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::tests::RamBackend;
    use crate::memory::backends::Generic;
    use crate::memory::store::JsonlStore;

    #[test]
    fn test_mirror_store_conformance() {
        let mirror = Mirror::new(Arc::new(Generic::new(RamBackend::default())), vec![("r1".into(), Arc::new(Generic::new(RamBackend::default())))]);
        crate::memory::store::tests::conformance(&mirror);
    }

    #[test]
    fn test_one_session_in_three_replicas_and_a_late_one_catches_up() {
        let root = std::env::temp_dir().join(format!("cluaiz-mirror-test-{}", uuid::Uuid::new_v4().simple()));
        let primary: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let r1: Arc<dyn EventStore> = Arc::new(JsonlStore::new(root.join("r1")));
        let r2: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let r3: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let mirror = Mirror::new(primary.clone(), vec![("r1".into(), r1.clone()), ("r2".into(), r2.clone()), ("r3".into(), r3.clone())]);
        let message = |t: &str| NewEvent::new("message", serde_json::json!({ "role": "user", "text": t }));
        mirror.append("c", vec![message("a"), message("b")]).unwrap();
        mirror.set_header("c", HeaderChange { title: Some(Some("T".into())), ..Default::default() }).unwrap();
        mirror.sync_now();
        for replica in [&r1, &r2, &r3] {
            assert_eq!(replica.read("c").unwrap().events, primary.read("c").unwrap().events);
            assert_eq!(replica.header("c").unwrap().unwrap().title.as_deref(), Some("T"));
        }
        // A fourth store joins late (it was down): it gets everything once, then only what is new
        let late: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let joined = Mirror::new(primary.clone(), vec![("late".into(), late.clone())]);
        joined.sync_now();
        joined.append("c", vec![message("c")]).unwrap();
        joined.sync_now();
        joined.sync_now();
        assert_eq!(late.read("c").unwrap().events.iter().map(|e| e.seq).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(joined.status()[0].last_error.is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
