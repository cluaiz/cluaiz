//! Approvals: the user's yes for one exact call. An approval is bound to the
//! principal, the method and a hash of the params, is used once, and expires.

use crate::error::CepError;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

/// At most this many approvals are kept; used and expired ones go first
const MAX_KEPT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Used,
}

#[derive(Debug, Clone, Serialize)]
pub struct Approval {
    pub id: String,
    pub principal: String,
    pub method: String,
    /// What the user is shown: a path, a command, a tool
    pub target: String,
    #[serde(skip)]
    pub digest: [u8; 32],
    pub created_at: String,
    pub expires_at: String,
    pub status: Status,
    #[serde(skip)]
    expires_ms: u64,
}

/// The user's answer, for a caller that waits (the chat agent loop)
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub approved: bool,
    pub feedback: Option<String>,
}

pub struct ApprovalStore {
    ttl: Duration,
    items: Mutex<HashMap<String, Approval>>,
    answers: Mutex<Answers>,
}

/// Who waits for an answer, and the answers that came before anybody waited. One lock for both: an answer
/// meets its waiter whichever of the two comes first
#[derive(Default)]
struct Answers {
    waiters: HashMap<String, oneshot::Sender<Decision>>,
    /// With the time the approval ends (ms)
    early: HashMap<String, (u64, Decision)>,
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(crate) fn rfc3339(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_default()
}

/// SHA-256 of the params with object keys sorted, so key order never changes the hash
pub fn params_digest(params: &Value) -> [u8; 32] {
    fn canonical(value: &Value, out: &mut String) {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for (i, key) in keys.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push(':');
                    canonical(&map[key], out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    canonical(item, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut text = String::new();
    canonical(params, &mut text);
    Sha256::digest(text.as_bytes()).into()
}

/// The longest an approval stays open
const MAX_TTL: Duration = Duration::from_secs(90 * 24 * 3600);

impl ApprovalStore {
    pub fn new(ttl: Duration) -> Self {
        Self { ttl, items: Mutex::new(HashMap::new()), answers: Mutex::default() }
    }

    fn items(&self) -> std::sync::MutexGuard<'_, HashMap<String, Approval>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn answers(&self) -> std::sync::MutexGuard<'_, Answers> {
        self.answers.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn prune(items: &mut HashMap<String, Approval>, now: u64) {
        items.retain(|_, a| a.expires_ms > now && a.status != Status::Used && a.status != Status::Rejected);
        while items.len() >= MAX_KEPT {
            let Some(oldest) = items.values().min_by_key(|a| a.expires_ms).map(|a| a.id.clone()) else { break };
            items.remove(&oldest);
        }
    }

    /// A new pending approval, open for the store's usual time
    pub fn request(&self, principal: &str, method: &str, digest: [u8; 32], target: &str) -> Approval {
        self.request_for(principal, method, digest, target, None)
    }

    /// A new pending approval, open for `ttl` (at most 90 days) instead of the usual time:
    /// an automation's `approve` step may wait hours or days for the user
    pub fn request_for(&self, principal: &str, method: &str, digest: [u8; 32], target: &str, ttl: Option<Duration>) -> Approval {
        let now = now_ms();
        let ttl = ttl.unwrap_or(self.ttl).min(MAX_TTL);
        let expires_ms = now + ttl.as_millis() as u64;
        let approval = Approval {
            id: format!("ap_{}", uuid::Uuid::new_v4().simple()),
            principal: principal.into(),
            method: method.into(),
            target: target.into(),
            digest,
            created_at: rfc3339(now),
            expires_at: rfc3339(expires_ms),
            status: Status::Pending,
            expires_ms,
        };
        {
            let mut items = self.items();
            Self::prune(&mut items, now);
            items.insert(approval.id.clone(), approval.clone());
        }
        crate::events::publish("approval.requested", serde_json::json!({ "approval_id": approval.id, "method": approval.method, "principal": approval.principal }));
        approval
    }

    /// True once: when `id` is approved, not expired, and was made for this principal, method and
    /// params. It is then used up.
    pub fn consume(&self, id: &str, principal: &str, method: &str, digest: [u8; 32]) -> bool {
        let mut items = self.items();
        let Some(approval) = items.get_mut(id) else { return false };
        let valid = approval.status == Status::Approved
            && approval.expires_ms > now_ms()
            && approval.principal == principal
            && approval.method == method
            && approval.digest == digest;
        if valid {
            approval.status = Status::Used;
        }
        valid
    }

    /// The user's answer to a pending approval
    pub fn decide(&self, id: &str, approved: bool, feedback: Option<String>) -> Result<Approval, CepError> {
        let decided = {
            let mut items = self.items();
            let approval = items
                .get_mut(id)
                .filter(|a| a.expires_ms > now_ms())
                .ok_or_else(|| CepError::not_found("approval_not_found", format!("No pending approval {id}")))?;
            if approval.status != Status::Pending {
                return Err(CepError::conflict("approval_decided", format!("Approval {id} is already {:?}", approval.status)));
            }
            approval.status = if approved { Status::Approved } else { Status::Rejected };
            approval.clone()
        };
        let decision = Decision { approved, feedback };
        {
            let mut answers = self.answers();
            if let Some(waiter) = answers.waiters.remove(id) {
                let _ = waiter.send(decision);
            } else {
                let now = now_ms();
                answers.early.retain(|_, (ends, _)| *ends > now);
                if answers.early.len() >= MAX_KEPT {
                    let first = answers.early.iter().min_by_key(|(_, (ends, _))| *ends).map(|(id, _)| id.clone());
                    first.map(|id| answers.early.remove(&id));
                }
                answers.early.insert(id.to_string(), (decided.expires_ms, decision));
            }
        }
        crate::events::publish("approval.decided", serde_json::json!({ "approval_id": id, "status": if approved { "approved" } else { "rejected" } }));
        Ok(decided)
    }

    /// Waits for the user's answer to `id`, also when it was given before this call (the receiver ends if the
    /// approval is dropped)
    pub fn wait(&self, id: &str) -> oneshot::Receiver<Decision> {
        let (tx, rx) = oneshot::channel();
        let mut answers = self.answers();
        match answers.early.remove(id) {
            Some((_, decision)) => {
                let _ = tx.send(decision);
            }
            None => {
                answers.waiters.insert(id.to_string(), tx);
            }
        }
        rx
    }

    /// What the user was asked, also after the answer
    pub fn target(&self, id: &str) -> Option<String> {
        self.items().get(id).map(|a| a.target.clone())
    }

    /// Stops waiting (the caller gave up), and forgets a still-pending approval
    pub fn forget(&self, id: &str) {
        {
            let mut answers = self.answers();
            answers.waiters.remove(id);
            answers.early.remove(id);
        }
        let mut items = self.items();
        if items.get(id).is_some_and(|a| a.status == Status::Pending) {
            items.remove(id);
        }
    }

    pub fn pending(&self) -> Vec<Approval> {
        let now = now_ms();
        let mut items = self.items();
        Self::prune(&mut items, now);
        let mut pending: Vec<Approval> = items.values().filter(|a| a.status == Status::Pending).cloned().collect();
        pending.sort_by_key(|a| a.expires_ms);
        pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_an_approval_fits_one_call_once() {
        let store = ApprovalStore::new(Duration::from_secs(300));
        let digest = params_digest(&json!({"path": "D:/x", "text": "hi"}));
        let approval = store.request("extension:e", "fs.write", digest, "D:/x");
        // Not approved yet
        assert!(!store.consume(&approval.id, "extension:e", "fs.write", digest));
        store.decide(&approval.id, true, None).unwrap();
        // Other principal, method or params: no
        assert!(!store.consume(&approval.id, "token:t", "fs.write", digest));
        assert!(!store.consume(&approval.id, "extension:e", "fs.delete", digest));
        assert!(!store.consume(&approval.id, "extension:e", "fs.write", params_digest(&json!({"path": "D:/y"}))));
        assert!(store.consume(&approval.id, "extension:e", "fs.write", digest));
        // Used up
        assert!(!store.consume(&approval.id, "extension:e", "fs.write", digest));
        assert!(store.decide(&approval.id, true, None).is_err());
    }

    #[tokio::test]
    async fn test_an_answer_before_the_wait_is_not_lost() {
        let store = ApprovalStore::new(Duration::from_secs(300));
        for (approved, feedback) in [(false, Some("not now".to_string())), (true, None)] {
            let asked = store.request("p", "m", params_digest(&json!({})), "t");
            store.decide(&asked.id, approved, feedback.clone()).unwrap();
            // A look at the open approvals clears a refused one
            assert!(store.pending().is_empty());
            let answer = tokio::time::timeout(Duration::from_secs(1), store.wait(&asked.id)).await;
            assert_eq!(answer.expect("the answer is there").unwrap(), Decision { approved, feedback });
            store.forget(&asked.id);
        }
        // Not more than `MAX_KEPT` answers stay when nobody asks for them
        for _ in 0..MAX_KEPT + 20 {
            let asked = store.request("p", "m", params_digest(&json!({})), "t");
            store.decide(&asked.id, true, None).unwrap();
        }
        assert!(store.answers().early.len() <= MAX_KEPT);
    }

    #[test]
    fn test_one_approval_may_stay_open_longer() {
        let store = ApprovalStore::new(Duration::from_millis(0));
        let digest = params_digest(&json!({}));
        let quick = store.request("automation:f", "automations.run", digest, "x");
        let long = store.request_for("automation:f", "automations.run", digest, "x", Some(Duration::from_secs(4 * 3600)));
        assert!(store.decide(&quick.id, true, None).is_err(), "the usual time has passed");
        assert!(store.decide(&long.id, true, None).is_ok());
        let capped = store.request_for("automation:f", "automations.run", digest, "x", Some(Duration::from_secs(400 * 24 * 3600)));
        assert!(capped.expires_ms - now_ms() <= MAX_TTL.as_millis() as u64);
    }

    #[test]
    fn test_expiry_rejection_and_key_order() {
        let store = ApprovalStore::new(Duration::from_millis(0));
        let digest = params_digest(&json!({"a": 1, "b": [1, {"c": 2, "d": 3}]}));
        assert_eq!(digest, params_digest(&json!({"b": [1, {"d": 3, "c": 2}], "a": 1})));
        let expired = store.request("p", "m", digest, "t");
        assert!(store.decide(&expired.id, true, None).is_err());
        let store = ApprovalStore::new(Duration::from_secs(60));
        let rejected = store.request("p", "m", digest, "t");
        assert_eq!(store.pending().len(), 1);
        store.decide(&rejected.id, false, None).unwrap();
        assert!(!store.consume(&rejected.id, "p", "m", digest));
        assert!(store.pending().is_empty());
    }

    #[tokio::test]
    async fn test_a_waiter_gets_the_decision() {
        let store = ApprovalStore::new(Duration::from_secs(60));
        let approval = store.request("agent", "tools.call", [0; 32], "bash");
        let rx = store.wait(&approval.id);
        store.decide(&approval.id, true, Some("ok".into())).unwrap();
        assert_eq!(rx.await.unwrap(), Decision { approved: true, feedback: Some("ok".into()) });
    }
}
