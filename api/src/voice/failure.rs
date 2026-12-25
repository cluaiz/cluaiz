//! What a client learns when a turn fails: which model role, a stable reason, and whether trying
//! again can help. Messages and trace IDs stay in the Engine, they may hold paths or model text.
use cluaiz_cep::{error, CepError};
use serde_json::{json, Value};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Stt,
    Chat,
    Tts,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Stt => "stt",
            Role::Chat => "chat",
            Role::Tts => "tts",
        }
    }
}
/// The body of a `voice.error` event
pub fn report(role: Role, failed: &CepError) -> Value {
    let reason = match failed.code {
        error::TIMEOUT => "deadline",
        error::INTERNAL_ERROR => "internal",
        _ => failed.kind().filter(|k| stable(k)).unwrap_or("failed"),
    };
    let retryable = matches!(failed.code, error::TIMEOUT | error::UNAVAILABLE);
    json!({"role":role.name(),"reason":reason,"retryable":retryable})
}
fn stable(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 64
        && kind
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
/// A chat answer that is not a success. Its `error.code` says more than `error.type`: a full
/// queue is `busy` of type `rate_limit_error`.
pub fn from_chat(status: u16, body: &Value) -> CepError {
    let e = &body["error"];
    let kind = e["code"]
        .as_str()
        .or(e["type"].as_str())
        .unwrap_or("chat_failed");
    match status {
        408 | 429 | 500..=599 => CepError::unavailable(kind, "The chat model did not answer"),
        404 => CepError::not_found(kind, "The chat was refused"),
        _ => CepError::conflict(kind, "The chat was refused"),
    }
}
/// Reasons a background job may show: constants, so no path or model text can pass
const REASONS: [&str; 15] = [
    "agent_not_found",
    "busy",
    "empty_answer",
    "engine_error",
    "engine_load_error",
    "exceed_context_size_error",
    "forbidden",
    "model_not_found",
    "nothing_made",
    "only_thought",
    "provider_error",
    "read_only",
    "session_not_found",
    "session_store_unavailable",
    "tool_not_used",
];
pub fn constant(failed: &CepError) -> &'static str {
    if failed.code == error::TIMEOUT {
        return "deadline";
    }
    let kind = failed.kind().unwrap_or_default();
    REASONS.into_iter().find(|r| *r == kind).unwrap_or("worker_failed")
}
/// Whether the same job may succeed when it is started again
pub fn again(reason: &str) -> bool {
    matches!(
        reason,
        "busy" | "deadline" | "empty_answer" | "engine_error" | "nothing_made" | "only_thought" | "provider_error" | "session_store_unavailable" | "tool_not_used" | "worker_failed"
    )
}
