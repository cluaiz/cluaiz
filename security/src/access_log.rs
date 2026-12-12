//! The access log (`access.jsonl` in the home): one JSON line per sign-in outcome, for people to read
//! (CEP `security.access`, `security.summary`). It never holds a key, a hash of a key or a request body.
//! Rate limits do not count from this file: they count from in-memory counters (`rate_limit.rs`),
//! which are exact per window; this file may be off, filtered or rotated away.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 10 * 1024 * 1024;
const KEEP: usize = 3;

/// What happened to one request
pub const RESULTS: [&str; 7] = ["ok", "bad_key", "expired", "rate_limited", "source_denied", "scope_denied", "app_denied"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccessEntry {
    /// RFC 3339
    pub ts: String,
    /// The key's name, or `unknown` for a wrong key
    pub key: String,
    /// The client address, or `local` for the native pipe
    pub ip: String,
    #[serde(default)]
    pub user_agent: String,
    /// The HTTP route, or the CEP method for a refused call
    pub route: String,
    pub result: String,
}

/// Filters of `security.access`; each one absent matches everything
#[derive(Debug, Clone, Default)]
pub struct AccessFilter {
    pub key: Option<String>,
    pub ip: Option<String>,
    pub result: Option<String>,
    /// RFC 3339; lines at or after
    pub from: Option<String>,
    /// RFC 3339; lines before
    pub to: Option<String>,
}

impl AccessFilter {
    fn matches(&self, e: &AccessEntry) -> bool {
        // RFC 3339 times in UTC with the same format sort as text
        self.key.as_ref().is_none_or(|k| &e.key == k)
            && self.ip.as_ref().is_none_or(|ip| &e.ip == ip)
            && self.result.as_ref().is_none_or(|r| &e.result == r)
            && self.from.as_ref().is_none_or(|from| e.ts.as_str() >= from.as_str())
            && self.to.as_ref().is_none_or(|to| e.ts.as_str() < to.as_str())
    }
}

pub struct AccessLog {
    path: PathBuf,
    max_bytes: u64,
    write: Mutex<()>,
}

impl AccessLog {
    pub fn new(path: PathBuf, max_bytes: u64) -> Self {
        Self { path, max_bytes, write: Mutex::new(()) }
    }

    /// `access.jsonl` next to the CEP audit log in the selected home
    pub fn in_home() -> Self {
        Self::new(cluaiz_core::EnvironmentManager::current().global_dir.join("access.jsonl"), MAX_BYTES)
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    fn rotate(&self) {
        let numbered = |n: usize| PathBuf::from(format!("{}.{n}", self.path.display()));
        let _ = std::fs::remove_file(numbered(KEEP));
        for n in (1..KEEP).rev() {
            let _ = std::fs::rename(numbered(n), numbered(n + 1));
        }
        let _ = std::fs::rename(&self.path, numbered(1));
    }

    pub fn record(&self, entry: &AccessEntry) {
        let Ok(line) = serde_json::to_string(entry) else { return };
        let _guard = self.write.lock().unwrap_or_else(|e| e.into_inner());
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() >= self.max_bytes) {
            self.rotate();
        }
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = OpenOptions::new().create(true).append(true).open(&self.path).and_then(|mut f| writeln!(f, "{line}")) {
            tracing::warn!("access log line not written to {}: {e}", self.path.display());
        }
    }

    /// Every line of the current file, oldest first
    fn all(&self) -> Vec<AccessEntry> {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
    }

    /// The newest `limit` lines that match, newest first
    pub fn query(&self, filter: &AccessFilter, limit: usize) -> Vec<AccessEntry> {
        self.all().into_iter().rev().filter(|e| filter.matches(e)).take(limit).collect()
    }

    /// Counts and last-seen time per key and per client address. An address that never signed in with
    /// a valid key (`ok`) is marked `known: false`.
    pub fn summary(&self) -> serde_json::Value {
        #[derive(Default, Serialize)]
        struct Row {
            requests: u64,
            denied: u64,
            last_seen: String,
            #[serde(skip_serializing_if = "Option::is_none")]
            known: Option<bool>,
            results: BTreeMap<String, u64>,
        }
        let mut keys: BTreeMap<String, Row> = BTreeMap::new();
        let mut ips: BTreeMap<String, Row> = BTreeMap::new();
        for e in self.all() {
            for row in [keys.entry(e.key.clone()).or_default(), ips.entry(e.ip.clone()).or_default()] {
                row.requests += 1;
                row.denied += u64::from(e.result != "ok");
                row.last_seen = e.ts.clone();
                *row.results.entry(e.result.clone()).or_default() += 1;
            }
            let ip = ips.entry(e.ip.clone()).or_default();
            ip.known = Some(ip.known.unwrap_or(false) || e.result == "ok");
        }
        serde_json::json!({ "keys": keys, "ips": ips })
    }

    /// The client addresses each key signed in from (`ok` lines of the current file)
    pub fn seen_ips(&self) -> HashSet<(String, String)> {
        self.all().into_iter().filter(|e| e.result == "ok").map(|e| (e.key, e.ip)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(ts: &str, key: &str, ip: &str, result: &str) -> AccessEntry {
        AccessEntry { ts: ts.into(), key: key.into(), ip: ip.into(), user_agent: "curl/8".into(), route: "/v1/models".into(), result: result.into() }
    }

    #[test]
    fn lines_are_filtered_summarised_and_rotated() {
        let dir = std::env::temp_dir().join(format!("access-log-{}", uuid::Uuid::new_v4().simple()));
        let log = AccessLog::new(dir.join("access.jsonl"), 1_000_000);
        log.record(&entry("2026-12-06T10:00:00Z", "ci", "10.0.0.2", "ok"));
        log.record(&entry("2026-12-06T10:01:00Z", "unknown", "10.0.0.9", "bad_key"));
        log.record(&entry("2026-12-06T10:02:00Z", "ci", "10.0.0.2", "rate_limited"));
        let bad = log.query(&AccessFilter { result: Some("bad_key".into()), ..Default::default() }, 10);
        assert_eq!(bad.len(), 1);
        assert_eq!(log.query(&AccessFilter { key: Some("ci".into()), ..Default::default() }, 10)[0].result, "rate_limited", "newest first");
        let window = AccessFilter { from: Some("2026-12-06T10:01:00Z".into()), to: Some("2026-12-06T10:02:00Z".into()), ..Default::default() };
        assert_eq!(log.query(&window, 10).len(), 1);
        let summary = log.summary();
        assert_eq!((summary["keys"]["ci"]["requests"].as_u64(), summary["keys"]["ci"]["denied"].as_u64()), (Some(2), Some(1)));
        assert_eq!((summary["ips"]["10.0.0.2"]["known"].as_bool(), summary["ips"]["10.0.0.9"]["known"].as_bool()), (Some(true), Some(false)));
        assert!(log.seen_ips().contains(&("ci".to_string(), "10.0.0.2".to_string())));
        let text = std::fs::read_to_string(log.path()).unwrap();
        assert!(!text.contains("sk-cluaiz"), "no key is ever written");

        let small = AccessLog::new(dir.join("small.jsonl"), 200);
        for _ in 0..6 {
            small.record(&entry("2026-12-06T10:00:00Z", "ci", "10.0.0.2", "ok"));
        }
        assert!(dir.join("small.jsonl.1").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
