//! Derive caller, organisation and project from the current session header.
use super::{super::sessions, hub::Lane};
use crate::voice::{policy, refusal::conflict, session::Owner};
use cluaiz_agents::memory::{directory, store_for};
use cluaiz_cep::{Call, CepError};
use cluaiz_core::OrgVoice;
use serde_json::json;
/// `uses` are the methods the caller's key must be allowed to reach (`policy::CALL` or `policy::WORK`).
pub(super) async fn owner(call: &Call, chat: &str, uses: &[&str]) -> Result<Owner, CepError> {
    policy::allow(&call.principal, uses)?;
    if chat.trim().is_empty() || chat.len() > 256 {
        return Err(sessions::unknown_session(""));
    }
    sessions::gate_write(call, chat).await?;
    let user = sessions::user_of(call);
    let principal = call.principal.id.clone();
    let chat = chat.to_owned();
    tokio::task::spawn_blocking(move || {
        let header = store_for(&chat)
            .header(&chat)
            .map_err(|_| CepError::internal("voice.session"))?
            .filter(|h| {
                h.owner.is_some() && directory::may_open(h, &user) && directory::may_write(h, &user)
            })
            .ok_or_else(|| sessions::unknown_session(&chat))?;
        Ok(Owner {
            principal,
            organization: directory::org_of(&header).to_owned(),
            project: header.project_id,
            chat,
        })
    })
    .await
    .map_err(|_| CepError::internal("voice.session"))?
}
pub(super) async fn refresh(call: &Call, expected: &Owner, uses: &[&str]) -> Result<(), CepError> {
    if &owner(call, &expected.chat, uses).await? != expected {
        return Err(sessions::unknown_session(&expected.chat));
    }
    Ok(())
}
/// What the organisation chose for its calls. The Engine's own settings answer for one that chose
/// nothing, and for one that cannot be read now: that is no reason to end a turn.
pub(super) async fn org_voice(organization: &str) -> OrgVoice {
    let id = organization.to_owned();
    let read = tokio::task::spawn_blocking(move || directory::org(&id));
    match read.await {
        Ok(Ok(org)) => org.map(|o| o.settings.voice).unwrap_or_default(),
        Ok(Err(error)) => {
            tracing::warn!("The voice settings of {organization} were not read: {error}");
            OrgVoice::default()
        }
        Err(_) => OrgVoice::default(),
    }
}
pub(super) fn invalid(path: &str, message: &str) -> CepError {
    let problem = json!({ "path": path, "message": message });
    CepError::invalid_params(format!("{path}: {message}"), vec![problem], None)
}
/// The turn of a worker was interrupted, paused or ended: its result is dropped
pub(super) fn over() -> CepError {
    CepError::conflict("stale_turn", "This turn is over")
}
/// The client named another turn than the current one
pub(super) fn stale_turn(v: &Lane) -> CepError {
    let current = v.turn.as_ref().map(|t| (t.number, t.generation));
    let now = json!({ "turn": current.map(|c| c.0), "generation": current.map(|c| c.1) });
    conflict("stale_turn", "This is not the current turn", now)
}
pub(super) fn missing() -> CepError {
    CepError::not_found("call_not_found", "No active call")
}
