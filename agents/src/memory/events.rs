//! Events of a session's log. Every event is one JSON line: `v`, `id`, `session`, `seq`, `ts`, `kind`
//! and the kind's own fields.
//!
//! Kinds: `message` (user, assistant or system), `message.edited`, `message.retracted`,
//! `tool_call`, `tool_result`, `approval`, `context_edit` (load, unload, compaction).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const EVENT_VERSION: u32 = 1;

/// A logged event
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub v: u32,
    pub id: String,
    pub session: String,
    /// Position in the session's log, from 1
    pub seq: u64,
    /// RFC 3339, UTC
    pub ts: String,
    pub kind: String,
    /// The kind's own fields (role, text, msg_id, tool, args, result, …)
    #[serde(flatten)]
    pub data: Map<String, Value>,
}

/// An event to append; the store gives it its id, seq and time
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvent {
    pub kind: String,
    pub data: Map<String, Value>,
    /// When it happened (RFC 3339), for events imported from elsewhere; else the time of the append
    pub ts: Option<String>,
    /// The client's own id for this event. A retry with the same id is not stored again.
    pub id: Option<String>,
}

impl NewEvent {
    /// Who wrote it: `{"user": "<user id>"}` for a person, `{"agent": "<name>", "model": "<model>"}`
    /// for a model working as an agent (the main agent is `main`)
    pub fn by(mut self, author: Value) -> Self {
        self.data.insert("author".into(), author);
        self
    }

    /// `kind` with the fields of `data` (a JSON object; anything else gives no fields)
    pub fn new(kind: &str, data: Value) -> Self {
        let data = match data {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        Self { kind: kind.to_string(), data, ts: None, id: None }
    }

    /// The same event with the client's id (a retry with this id is stored once)
    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
}

/// Longest client event id
pub const MAX_CLIENT_ID: usize = 128;

/// A client id is 1 to 128 visible characters without spaces
pub fn valid_client_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_CLIENT_ID && id.chars().all(|c| c.is_ascii_graphic())
}

impl NewEvent {
    /// The event id: the client's when given, else a new one
    pub fn event_id(&self) -> String {
        self.id.clone().unwrap_or_else(|| format!("ev_{}", uuid::Uuid::new_v4().simple()))
    }
}

impl Event {
    pub fn str(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(Value::as_str)
    }
}

/// The author of a person's event
pub fn user_author(user: &str) -> Value {
    serde_json::json!({ "user": user })
}

/// The author of an agent's event
pub fn agent_author(agent: &str, model: &str) -> Value {
    if model.is_empty() {
        return serde_json::json!({ "agent": agent });
    }
    serde_json::json!({ "agent": agent, "model": model })
}
