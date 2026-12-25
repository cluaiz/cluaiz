//! Loads the models of a call when it opens, so that the first turn is as fast as the next ones.
use super::{hub::chat_log, media, models::Models, pipeline, work::Desk};
use crate::{
    handlers::chat::{chat_completions, ingest_events::history_messages, ExternalChatRequest, ExternalMessage, MessageContent},
    utils::slots::resolve_model_by_id,
    voice::session::Owner,
};
use axum::{extract::State, Json};
use cluaiz_cep::Call;
use std::{sync::Arc, time::{Duration, Instant}};
use tokio::sync::oneshot;

/// A load that takes less found the model ready
const READY: Duration = Duration::from_millis(100);

/// Nothing here fails the call: a model that cannot be loaded says so in the turn that needs it
pub(super) async fn models(desk: Desk, call: Call, owner: Owner, m: Models, greeting: oneshot::Receiver<()>) {
    let ctx = &desk.ctx;
    let began = Instant::now();
    let chat = async {
        let began = Instant::now();
        let gguf = |path: &std::path::PathBuf| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf"));
        if let Some(path) = Some(&m.settings.chat).filter(|_| !m.cloud).and_then(|id| resolve_model_by_id(id)).filter(gguf) {
            // The settings a turn loads it with, or it would load once more
            let settings = cluaiz_core::Settings::current();
            if let Err(why) = ctx.state.host.ensure_loaded(&m.settings.chat, &path, &settings).await {
                tracing::warn!("The chat model of the call was not loaded ahead: {why}");
            }
        }
        began.elapsed()
    };
    // The user talks first
    let (_, chat) = tokio::join!(media::warm_recognition(ctx, &call, &m), chat);
    if chat > READY {
        // The chat model comes first on a GPU and may have taken the place of the other one
        media::warm_recognition(ctx, &call, &m).await;
    }
    let voice = async {
        if m.speak {
            media::warm_voice(ctx, &call, &m).await;
        }
    };
    // The words the voice begins with are short and come first: on a CPU the instructions take half a minute
    let read = async {
        let _ = greeting.await;
        instructions(&desk, &call, &owner, &m).await;
    };
    tokio::join!(voice, read);
    tracing::info!(ms = began.elapsed().as_millis() as u64, "The models of the call are loaded");
}

/// A request with the prompt of the talk (instructions, functions, the chat until now) and `words` after it. The
/// model has read all of it but the words, when its slot still holds the talk. Nothing is written to the chat
pub(super) async fn in_talk(desk: &Desk, call: &Call, owner: &Owner, m: &Models, words: String) -> Option<ExternalChatRequest> {
    let mut req = pipeline::request(desk, call, owner, m, true, &Arc::default()).await.ok()?;
    let chat = owner.chat.clone();
    let before = tokio::task::spawn_blocking(move || {
        (history_messages(&chat), cluaiz_agents::memory::backends::config::route_of(&chat))
    });
    (req.messages, req.project_id) = before.await.ok()?;
    req.messages.push(ExternalMessage { role: "user".into(), content: MessageContent::Text(words), ..Default::default() });
    (req.history, req.storage) = (None, Some("none".into()));
    Some(req)
}
/// Lets the chat model read what stands before the first question of the call: its instructions, the functions
/// and the chat until now. It keeps that, and the first question then needs only its own words to be read.
/// Nothing is written to the chat
async fn instructions(desk: &Desk, call: &Call, owner: &Owner, m: &Models) {
    if m.cloud {
        return;
    }
    // A first question that comes meanwhile waits for this lock and then finds the instructions read. Beside
    // this it would read them again in another slot. A question that is there already needs no reading ahead
    let Ok(_reading) = chat_log(&owner.chat).try_lock_owned() else { return };
    let Some(mut req) = in_talk(desk, call, owner, m, "?".into()).await else { return };
    req.max_tokens = Some(1);
    // The answer is not used, so nothing may be done for it
    req.max_steps = Some(1);
    req.caller_user = Some(super::super::sessions::user_of(call));
    let reply = Box::pin(chat_completions(State(desk.ctx.state.clone()), Json(req))).await;
    if !reply.status().is_success() {
        tracing::info!("[Voice] The chat model did not read its instructions ahead: {}", reply.status());
    }
}
