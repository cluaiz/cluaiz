//! Step 2 of a chat request: the conversation. The chat's ledger, the history rendered as the
//! model saw it, durable notes, the workspace's agent files and the event log. Moved from
//! `prepare` unchanged.

use super::*;

pub(super) struct PrepareHistoryStep {
    pub(super) validated_max_tokens: Option<usize>,
    pub(super) skip_brain: bool,
    pub(super) ledger_chat: Option<String>,
    pub(super) live_conversation: Option<u64>,
    pub(super) ledger: Option<cluaiz_agents::ChatLedger>,
    pub(super) tool_ids_to_compile: Vec<String>,
    pub(super) inline_tool_ids: Vec<String>,
    pub(super) history_mode: context_plan::HistoryMode,
    pub(super) policy: cluaiz_context::Policy,
    pub(super) native_tools: bool,
    pub(super) tool_role: bool,
    pub(super) render_ms: u64,
    pub(super) augmented_messages: Vec<super::super::types::ExternalMessage>,
    pub(super) origin: Vec<Option<usize>>,
    pub(super) note_user: Option<String>,
    pub(super) asked_by: Option<String>,
    pub(super) z0_note_ids: Vec<String>,
    pub(super) z0_notes: Vec<cluaiz_agents::memory::notes::Note>,
    pub(super) block_notes: Vec<cluaiz_agents::memory::notes::Note>,
    pub(super) project: Option<super::super::project::Project>,
    pub(super) project_text: String,
    pub(super) ingest_ms: u64,
    pub(super) current_turn_key: Option<String>,
    pub(super) earlier_keys: Vec<String>,
}

pub(super) async fn prepare_history(state: &Arc<AppState>, request: &ExternalChatRequest, request_id: &str, provider: &Option<Arc<crate::providers::ProviderRun>>, dynamic_context_limit: usize, chat_tmpl: &Option<String>, resolved_model_name: &str) -> Result<PrepareHistoryStep, axum::response::Response> {
    let validated_max_tokens = request.answer_limit().map(|t| t.min(dynamic_context_limit));
    let skip_brain = matches!(request.temporary_chat, Some(TemporaryChatMode::Strict));

    // The chat's ledger: what the Engine added to its earlier turns (tool hints and tool
    // steps), which the client does not send back. Private chats keep none.
    let ledger_chat = request.session_id.clone().filter(|_| request.temporary_chat.is_none());
    // Without a session id the conversation's ledger lives in memory only, so its next turn
    // renders this one the same way and reuses the KV cache (`live_ledger`)
    let live_conversation = (request.session_id.is_none() && request.temporary_chat.is_none())
        .then(|| super::super::live_ledger::conversation(&request.messages));
    let ledger = match (&ledger_chat, live_conversation) {
        (Some(chat), _) => Some(cluaiz_agents::ChatLedger::get(chat)),
        (None, Some(conversation)) => super::super::live_ledger::get(conversation),
        (None, None) => None,
    };
    if let (Some(chat), Some(saved)) = (&ledger_chat, &ledger) {
        // After a restart the chat's loaded tools come back from disk
        cluaiz_agents::SessionToolManager::restore_if_missing(chat, saved.bindings.clone());
    }

    // 🚀 RESOLVE ACTIVE SESSION TOOLS & COMPILE MARKET-STANDARD PROMPT SCHEMAS
    // Tools bound by the client go into the system prompt; tools the model loaded with
    // load_tool stay in the conversation where they were loaded.
    let mut tool_ids_to_compile: Vec<String> = Vec::new();
    let mut inline_tool_ids: Vec<String> = Vec::new();

    if let Some(ref sid) = request.session_id {
        let session_tools = cluaiz_agents::SessionToolManager::get_session_tools(sid);
        for tool_binding in session_tools {
            if tool_binding.inline {
                inline_tool_ids.push(tool_binding.id);
            } else if !tool_ids_to_compile.contains(&tool_binding.id) {
                tool_ids_to_compile.push(tool_binding.id);
            }
        }
    }

    // Earlier turns as the model saw them: each user message gets back the block the Engine
    // put in front of it, followed by that turn's tool steps
    let history_mode = context_plan::HistoryMode::parse(request.history_mode.as_deref());
    let policy = context_plan::policy(request.context_policy.as_ref());
    // Native tool calls: the template renders tool turns itself, so results are tool messages
    // A provider's model: OpenAI function calling, results as `tool` messages
    let native_tools = policy.tool_format == "native" && (provider.is_some() || super::super::tool_turns::template_renders_tools(chat_tmpl.as_deref()));
    let tool_role = native_tools || provider.is_some() || super::super::tool_turns::template_has_tool_role(chat_tmpl.as_deref());
    let render_started = std::time::Instant::now();
    let rendered = context_plan::render_history(&request.messages, ledger.as_ref(), tool_role, history_mode, policy.recent_turns_min, provider.as_ref().map(|run| &run.target));
    let render_ms = render_started.elapsed().as_millis() as u64;
    let mut augmented_messages = rendered.messages;
    let mut origin = rendered.origin;
    if !request.plain_prompt {
        context_plan::ask_before(&mut augmented_messages, &mut origin);
    }
    // Who the answer is for: only what that person may open goes into it
    let session = request.session_id.as_deref().filter(|_| request.caller_user.is_none());
    let session = session.map(|id| cluaiz_agents::memory::store_for(id).header(id)).transpose()
        .map_err(|error| error_response(request, request_id, format!("The session store could not be read: {error}"), "server_error", Some("session_store_unavailable")))?.flatten();
    let reader = super::super::project::reader(request.caller_user.as_deref(), session.as_ref());
    // Durable notes: pinned ones go into the system prompt, chosen when the chat starts (and
    // kept in its ledger, so the system prompt stays the same); later ones travel with the
    // message, like the ones that fit it
    let workspace = super::super::recall::current_workspace();
    let note_query = request.messages.last().map(|m| m.content.text_content()).unwrap_or_default();
    let note_user = super::super::recall::note_user(request.user.as_deref());
    // A plain prompt (Ollama's /api/generate and /api/chat) gets none of what the Engine adds:
    // no notes, no agent files, no Engine tools; only the client's own tools (`plain_prompt`)
    let (pinned_notes, relevant_notes) = if request.plain_prompt {
        (Vec::new(), Vec::new())
    } else {
        super::super::recall::notes_for(state, &policy, note_user.as_deref(), ledger_chat.as_deref(), &workspace, &note_query, &reader).await.map_err(|error| error_response(request, request_id, format!("The notes store could not be read: {error}"), "server_error", Some("notes_unavailable")))?
    };
    let starting = ledger.as_ref().is_none_or(|saved| saved.turns.is_empty() && saved.notes.is_none())
        && request.messages.iter().filter(|m| !m.role.eq_ignore_ascii_case("system")).count() <= 1;
    let z0_note_ids: Vec<String> = match ledger.as_ref().and_then(|saved| saved.notes.clone()) {
        Some(ids) if !starting => ids,
        _ => pinned_notes.iter().map(|n| n.id.clone()).collect(),
    };
    let z0_notes: Vec<_> = pinned_notes.iter().filter(|n| z0_note_ids.contains(&n.id)).cloned().collect();
    let mut block_notes: Vec<_> = pinned_notes.iter().filter(|n| !z0_note_ids.contains(&n.id)).cloned().collect();
    block_notes.extend(relevant_notes);
    // The workspace's agent files (AGENTS.md, .agents/), as the terminal agent reads them: the
    // same files give the same text, so the system prompt stays the same while they do
    let can_call = request.tool_choice_mode().map_or(true, |choice| choice.mode != "none");
    let project = if request.plain_prompt { None } else { super::super::project::for_chat(&policy, dynamic_context_limit, skip_brain, &reader, can_call)
        .map_err(|error| error_response(request, request_id, error, "server_error", Some("project_memory_unavailable")))? };
    let project_text = project.as_ref().map(|p| p.prompt.text.clone()).unwrap_or_default();
    context_plan::inject(&mut augmented_messages, &mut origin, "", &project_text);
    context_plan::inject(&mut augmented_messages, &mut origin, "", &super::super::recall::notes_system(&z0_notes));
    context_plan::inject(&mut augmented_messages, &mut origin, "", request.turn_instruction.as_deref().unwrap_or_default());
    // The chat's event log: what the client sent (a preview changes nothing)
    let ingest_started = std::time::Instant::now();
    if let (Some(chat), false) = (&ledger_chat, request.preview) {
        super::super::ingest_events::ingest_request(chat, &request.messages, &resolved_model_name, Some(&reader).filter(|user| !user.is_empty()).map(String::as_str));
    }
    let ingest_ms = ingest_started.elapsed().as_millis() as u64;
    let current_turn_key = rendered.current_key;
    let earlier_keys = rendered.earlier_keys;
    let asked_by = Some(reader).filter(|user| !user.is_empty());
    Ok(PrepareHistoryStep { asked_by, validated_max_tokens, skip_brain, ledger_chat, live_conversation, ledger, tool_ids_to_compile, inline_tool_ids, history_mode, policy, native_tools, tool_role, render_ms, augmented_messages, origin, note_user, z0_note_ids, z0_notes, block_notes, project, project_text, ingest_ms, current_turn_key, earlier_keys })
}
