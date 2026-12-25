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
    /// The installed model of the job. `None`: a provider's model, which uses no slot of this machine
    pub model: Option<String>,
    /// The installed chat models of the open calls and of the running jobs
    pub in_use: Vec<String>,
    /// `voice.max_jobs_per_user`
    pub per_user: usize,
    /// The session the job works in. Jobs of one session run one after the other, so together they take one slot
    pub session: String,
}
impl Room {
    /// `own` counts the running jobs of this user, `local` those of all users on installed models. One
    /// slot stays free for the calls. A model switch waits until the running turns end, so a job with
    /// another installed model would stop every open call.
    pub fn admit(&self, own: usize, local: usize) -> Result<(), CepError> {
        if own >= self.per_user {
            let now = json!({ "running": own, "limit": self.per_user });
            let message = "The user has as many running jobs as voice.max_jobs_per_user allows";
            return Err(conflict("job_limit", message, now));
        }
        let Some(model) = &self.model else {
            return Ok(());
        };
        background(self.slots)?;
        if local + 1 >= self.slots as usize {
            let now = json!({ "running": local, "slots": self.slots });
            let message = "The other slots run background jobs. Wait for one, or raise serving.slots";
            return Err(conflict("slots_busy", message, now));
        }
        if self.in_use.iter().any(|m| m != model) {
            let message = "An open call or a running job uses another installed model";
            return Err(conflict("other_model", message, json!({ "model": model })));
        }
        Ok(())
    }
}
