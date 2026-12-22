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
    /// The first answer to this request ID, or `None` when it is new and there is room for it.
    pub fn find(
        &mut self,
        user: &str,
        id: &str,
        digest: [u8; 32],
        now: Instant,
    ) -> Result<Option<Value>, CepError> {
        self.entries
            .retain(|_, e| now.saturating_duration_since(e.at) < self.keep);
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
            return Err(CepError::conflict("work_limit", "Too many recent requests"));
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
