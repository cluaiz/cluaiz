//! Saved records that cannot be read: cut off, empty, or of a form this version does not know.
//!
//! Such a record stays in its store as it is and the rest goes on without it: a list leaves it out, reading it alone
//! is an error (so no access check says yes and no writer takes it for a missing one), and it is named here by its
//! kind and id, once in the log and in [`list`] for the client. Its content is named nowhere.

use anyhow::Result;
use serde::{de::DeserializeOwned, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;

static FOUND: Mutex<BTreeSet<Unreadable>> = Mutex::new(BTreeSet::new());

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Unreadable {
    pub kind: String,
    pub id: String,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The saved {} `{}` cannot be read", self.kind, self.id)
    }
}

impl std::error::Error for Unreadable {}

fn found() -> std::sync::MutexGuard<'static, BTreeSet<Unreadable>> {
    FOUND.lock().unwrap_or_else(|e| e.into_inner())
}

/// Names a record that cannot be read; the error says no more than that
pub fn name(kind: &str, id: &str) -> anyhow::Error {
    let record = Unreadable { kind: kind.into(), id: id.into() };
    if found().insert(record.clone()) {
        tracing::warn!("⚠️ [Memory] {record}. It stays as it is and is left out");
    }
    record.into()
}

/// The record in `body`, which is `kind` `id`
pub fn parse<T: DeserializeOwned>(kind: &str, id: &str, body: &[u8]) -> Result<T> {
    match serde_json::from_slice(body) {
        Ok(record) => {
            forget(kind, id);
            Ok(record)
        }
        Err(_) => Err(name(kind, id)),
    }
}

/// The record in the file at `path`; None when there is no file
pub fn file<T: DeserializeOwned>(kind: &str, id: &str, path: &Path) -> Result<Option<T>> {
    match std::fs::read(path) {
        Ok(body) => parse(kind, id, &body).map(Some),
        Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => Ok(None),
        Err(_) => Err(name(kind, id)),
    }
}

/// It was repaired or deleted
pub fn forget(kind: &str, id: &str) {
    let mut found = found();
    if !found.is_empty() {
        found.remove(&Unreadable { kind: kind.into(), id: id.into() });
    }
}

/// Whether the error is about one record, not about its store
pub fn is(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Unreadable>().is_some()
}

/// What could not be read since the Engine started, by kind and id
pub fn list() -> Vec<Unreadable> {
    found().iter().cloned().collect()
}
