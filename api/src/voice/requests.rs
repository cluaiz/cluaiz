//! Recent `work.start` requests, so a repeated request returns its first job. Each user has a share
//! of the memory: one user with many requests never blocks another user's first one.
use cluaiz_cep::CepError;
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
struct Entry {
    digest: [u8; 32],
    at: Instant,
    view: Value,
}
pub struct Requests {
    entries: HashMap<(String, String), Entry>,
    capacity: usize,
    per_user: usize,
    keep: Duration,
}
impl Requests {
    pub fn new(capacity: usize, per_user: usize, keep: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            capacity,
            per_user,
            keep,
        }
    }
    pub fn set_limits(&mut self, capacity: usize, per_user: usize, keep: Duration) {
        (self.capacity, self.per_user, self.keep) = (capacity, per_user, keep);
    }
    /// Forgets the oldest request whose job has ended when a new request `id` finds no room: one of
    /// this user's own when their share is full, otherwise the oldest of all.
    pub fn make_room(&mut self, user: &str, id: &str, now: Instant, ended: impl Fn(&Value) -> bool) {
        self.expire(now);
        if self.entries.contains_key(&(user.to_owned(), id.to_owned())) {
            return;
        }
        let full_share = self.entries.keys().filter(|(u, _)| u == user).count() >= self.per_user;
        if !full_share && self.entries.len() < self.capacity {
            return;
        }
        let candidates = self.entries.iter().filter(|((u, _), _)| !full_share || u == user);
        let oldest = candidates.filter(|(_, e)| ended(&e.view)).min_by_key(|(_, e)| e.at);
        if let Some(key) = oldest.map(|(key, _)| key.clone()) {
            self.entries.remove(&key);
        }
    }
    fn expire(&mut self, now: Instant) {
        self.entries
            .retain(|_, e| now.saturating_duration_since(e.at) < self.keep);
    }
    /// The first answer to this request ID, or `None` when it is new and there is room for it.
    pub fn find(
        &mut self,
        user: &str,
        id: &str,
        digest: [u8; 32],
        now: Instant,
    ) -> Result<Option<Value>, CepError> {
        self.expire(now);
        if let Some(e) = self.entries.get(&(user.to_owned(), id.to_owned())) {
            return if e.digest == digest {
                Ok(Some(e.view.clone()))
            } else {
                Err(CepError::conflict(
                    "request_conflict",
                    "Request ID already used",
                ))
            };
        }
        let own = self.entries.keys().filter(|(u, _)| u == user).count();
        if own >= self.per_user || self.entries.len() >= self.capacity {
            return Err(CepError::conflict("work_limit", "Too many background jobs are remembered; wait until one ends"));
        }
        Ok(None)
    }
    pub fn keep(&mut self, user: &str, id: &str, digest: [u8; 32], now: Instant, view: Value) {
        self.entries.insert(
            (user.to_owned(), id.to_owned()),
            Entry {
                digest,
                at: now,
                view,
            },
        );
    }
}
