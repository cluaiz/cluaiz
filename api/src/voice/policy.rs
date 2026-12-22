//! What a caller and the serving settings must allow before a call or a background job starts.
use super::refusal::conflict;
use cluaiz_cep::{CepError, Principal, Scope};
use serde_json::json;
/// A call reads the session, listens, speaks and chats.
pub const CALL: [&str; 5] = [
    "sessions.get",
    "chat.send",
    "audio.run",
    "audio.languages",
    "audio.voices",
];
/// A background job reads the session and lets one of its agents chat.
pub const WORK: [&str; 3] = ["sessions.get", "chat.send", "agents.run"];
/// An API key limited to some groups needs every group the work goes through, so `voice.*` or
/// `work.*` never opens a group the key was not given.
pub fn allow(principal: &Principal, uses: &[&str]) -> Result<(), CepError> {
    for scope in [Scope::Read, Scope::Write, Scope::Exec] {
        principal.allow(scope, false)?;
    }
    match uses.iter().find(|m| !principal.allows_method(m)) {
        Some(m) => Err(CepError::forbidden(&format!(
            "group {}",
            m.split('.').next().unwrap_or(m)
        ))),
        None => Ok(()),
    }
}
/// A background job answers with the chat model, which runs one turn per slot (`serving.slots`).
/// With one slot the job would hold the model and the caller would wait for it, so it is refused.
pub fn background(slots: u32) -> Result<(), CepError> {
    if slots >= 2 {
        return Ok(());
    }
    Err(CepError::conflict(
        "needs_2_slots",
        "Background work needs 2 slots, so the call can go on while it runs. Set serving.slots to 2 or more",
    ))
}
/// What decides whether one more job may start now
pub struct Room {
    /// `serving.slots`
    pub slots: u32,
    /// The model of the job's agent
    pub model: String,
    /// The chat model of every open call of this Engine
    pub open_calls: Vec<String>,
}
impl Room {
    /// `running` counts the jobs of all users. One slot stays free for the calls. A model switch waits
    /// until the running turns end, so a job with another model would stop every open call.
    pub fn admit(&self, running: usize) -> Result<(), CepError> {
        background(self.slots)?;
        if running + 1 >= self.slots as usize {
            let now = json!({ "running": running, "slots": self.slots });
            let message = "The other slots run background jobs. Wait for one, or raise serving.slots";
            return Err(conflict("slots_busy", message, now));
        }
        if self.open_calls.iter().any(|m| *m != self.model) {
            let message = "The agent needs the same model as the open calls";
            return Err(conflict("other_model", message, json!({ "model": self.model })));
        }
        Ok(())
    }
}
