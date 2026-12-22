//! What a caller and the serving settings must allow before a call or a background job starts.
use cluaiz_cep::{CepError, Principal, Scope};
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
