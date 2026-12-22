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
