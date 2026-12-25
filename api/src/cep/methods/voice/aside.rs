//! A question of a call to its chat model beside the talk: nothing of it is written to the chat, the model
//! gets only what stands in the question, and dropping it stops the model.
use super::{access::*, models::Models, work::Desk};
use crate::{
    handlers::chat::{chat_completions, ingest_events::history_messages, ExternalChatRequest},
    voice::{board::short, policy, session::Owner},
};
use axum::{extract::State, Json};
use cluaiz_cep::Call;
use serde_json::{json, Value};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
/// Lines of the chat that such a question has
const BEFORE: usize = 6;

/// Stops the model when nobody waits for its words any more
struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
/// The message of the model. `more` are fields of the request: its messages, functions and limit.
/// `None`: it did not work, and the call goes on
pub(super) async fn ask(desk: &Desk, call: &Call, owner: &Owner, m: &Models, more: Value) -> Option<Value> {
    refresh(call, owner, &policy::CALL).await.ok()?;
    let org = org_voice(&owner.organization).await;
    let (think_mode, effort) = cluaiz_core::Settings::current().voice.thinking(&org);
    let mut body = json!({"model":m.settings.chat,"storage":"none","tool_search":false,"stream":false,
        "think_mode":think_mode,"reasoning_effort":effort});
    if let (Some(body), Value::Object(more)) = (body.as_object_mut(), more) {
        body.extend(more);
    }
    let mut req: ExternalChatRequest = serde_json::from_value(body).ok()?;
    // Nothing of the chat or the project: it stays short
    req.plain_prompt = true;
    send(desk, call, req).await
}
/// The same for a request that is made already
pub(super) async fn send(desk: &Desk, call: &Call, mut req: ExternalChatRequest) -> Option<Value> {
    req.caller_user = Some(super::super::sessions::user_of(call));
    let stop = Stop(Arc::default());
    req.turn_cancel = Some(stop.0.clone());
    let state = desk.ctx.state.clone();
    // A task of its own: a model that is still loading for it goes on for the next question
    let reply = tokio::spawn(async move { Box::pin(chat_completions(State(state), Json(req))).await }).await.ok()?;
    if !reply.status().is_success() {
        tracing::info!("[Voice] The chat model answered a question beside the talk with {}", reply.status());
        return None;
    }
    let bytes = axum::body::to_bytes(reply.into_body(), 1 << 20).await.ok()?;
    let mut reply: Value = serde_json::from_slice(&bytes).ok()?;
    Some(reply["choices"][0]["message"].take())
}
/// The last lines of the chat, each cut to one line
pub(super) async fn before(chat: &str) -> String {
    let chat = chat.to_owned();
    let lines = tokio::task::spawn_blocking(move || {
        let all = history_messages(&chat);
        let spoken = all.iter().filter(|m| m.role != "system" && !m.content.text_content().trim().is_empty());
        let lines: Vec<_> = spoken.map(|m| {
            let who = if m.job.is_some() { "A colleague" } else if m.role == "user" { "User" } else { "You" };
            format!("{who}: {}", short(&m.content.text_content()))
        }).collect();
        lines[lines.len().saturating_sub(BEFORE)..].to_vec()
    });
    or_none(&lines.await.unwrap_or_default())
}
/// The running jobs of the chat, one in a line
pub(super) async fn running(chat: &str) -> String {
    let jobs = super::work::list(chat).await.unwrap_or_default();
    let open = jobs.iter().filter(|j| matches!(j["status"].as_str(), Some("working" | "input_required")));
    or_none(&open.map(line).collect::<Vec<_>>())
}
fn line(job: &Value) -> String {
    let field = |name: &str| job[name].as_str().unwrap_or_default();
    format!("- {} (\"{}\"): {}", field("agent_name"), field("title"), field("text"))
}
fn or_none(lines: &[String]) -> String {
    if lines.is_empty() { "nothing".to_owned() } else { lines.join("\n") }
}
