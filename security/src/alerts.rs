//! Security alerts: a rate limit was hit, a burst of wrong keys came from one address, a key was used
//! from a new address, a key expires soon. Each alert is also sent as the Engine event
//! `security.alert_raised` (CEP `system.events`), the way agent and task notices reach the App. Events live in
//! memory only and have no read state, so alerts are also kept in `security-alerts.json` (the newest
//! 500) for CEP `security.alerts` and `cluaiz security alerts`. The same alert (kind and subject) is not
//! raised again within `REPEAT_SECONDS`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// Alerts kept in the file
const KEEP: usize = 500;
/// The same kind and subject is raised at most once in this time
pub const REPEAT_SECONDS: i64 = 600;

pub const KINDS: [&str; 4] = ["rate_limited", "bad_key_burst", "new_ip", "expires_soon"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    /// From 1, one higher for each alert
    pub id: u64,
    /// RFC 3339
    pub at: String,
    pub kind: String,
    /// The key's name, when the alert is about a key
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    pub message: String,
    #[serde(default)]
    pub read: bool,
}

pub struct Alerts {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Alerts {
    pub fn new(path: PathBuf) -> Self {
        Self { path, lock: Mutex::new(()) }
    }

    pub fn in_home() -> Self {
        Self::new(cluaiz_core::EnvironmentManager::current().global_dir.join("security-alerts.json"))
    }

    fn load(&self) -> Vec<Alert> {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, alerts: &[Alert]) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("json.tmp");
        if serde_json::to_vec_pretty(alerts).ok().and_then(|data| std::fs::write(&tmp, data).ok()).is_some() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    /// Raises an alert unless the same kind and subject was raised in the last `REPEAT_SECONDS`;
    /// returns it when raised
    pub fn raise(&self, kind: &str, key: Option<&str>, ip: Option<&str>, message: String, now: chrono::DateTime<chrono::Utc>) -> Option<Alert> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut alerts = self.load();
        let recent = alerts.iter().rev().any(|a| {
            a.kind == kind
                && a.key.as_deref() == key
                && a.ip.as_deref() == ip
                && chrono::DateTime::parse_from_rfc3339(&a.at).is_ok_and(|at| (now - at.with_timezone(&chrono::Utc)).num_seconds() < REPEAT_SECONDS)
        });
        if recent {
            return None;
        }
        let alert = Alert {
            id: alerts.last().map_or(1, |a| a.id + 1),
            at: now.to_rfc3339(),
            kind: kind.to_string(),
            key: key.map(str::to_string),
            ip: ip.map(str::to_string),
            message,
            read: false,
        };
        alerts.push(alert.clone());
        let over = alerts.len().saturating_sub(KEEP);
        alerts.drain(..over);
        self.save(&alerts);
        cluaiz_cep::events::publish("security.alert_raised", serde_json::to_value(&alert).unwrap_or_default());
        Some(alert)
    }

    /// Alerts, newest first; only unread ones when `unread_only`
    pub fn list(&self, unread_only: bool, limit: usize) -> Vec<Alert> {
        self.load().into_iter().rev().filter(|a| !unread_only || !a.read).take(limit).collect()
    }

    /// Marks the given alerts read (all when `ids` is empty); returns how many changed
    pub fn mark_read(&self, ids: &[u64]) -> usize {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut alerts = self.load();
        let mut changed = 0;
        for alert in alerts.iter_mut().filter(|a| !a.read && (ids.is_empty() || ids.contains(&a.id))) {
            alert.read = true;
            changed += 1;
        }
        if changed > 0 {
            self.save(&alerts);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_are_kept_not_repeated_and_marked_read() {
        let dir = std::env::temp_dir().join(format!("alerts-{}", uuid::Uuid::new_v4().simple()));
        let alerts = Alerts::new(dir.join("security-alerts.json"));
        let t0 = crate::api_keys::parse_expiry("2026-12-06T10:00:00Z").unwrap();
        assert!(alerts.raise("new_ip", Some("ci"), Some("10.0.0.2"), "x".into(), t0).is_some());
        assert!(alerts.raise("new_ip", Some("ci"), Some("10.0.0.2"), "x".into(), t0 + chrono::Duration::seconds(60)).is_none(), "repeat within 10 minutes");
        assert!(alerts.raise("new_ip", Some("ci"), Some("10.0.0.3"), "x".into(), t0).is_some(), "another address is another alert");
        assert!(alerts.raise("new_ip", Some("ci"), Some("10.0.0.2"), "x".into(), t0 + chrono::Duration::seconds(REPEAT_SECONDS)).is_some());
        assert_eq!(alerts.list(true, 10).len(), 3);
        assert_eq!(alerts.mark_read(&[1]), 1);
        assert_eq!(alerts.list(true, 10).len(), 2);
        assert_eq!(alerts.mark_read(&[]), 2);
        assert!(alerts.list(true, 10).is_empty());
        assert_eq!(alerts.list(false, 10)[0].id, 3, "newest first");
        let _ = std::fs::remove_dir_all(dir);
    }
}
