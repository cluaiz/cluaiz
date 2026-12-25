//! The turn after its answer: saving the KV (`TurnMemory`), the final-answer step without tools,
//! media continuations, usage and context reports and recording the turn in the chat ledger.
//! Moved here from `preflight.rs` unchanged; `preflight.rs` re-exports the public items.

use super::*;

/// Saves the chat's KV once its turn has ended: on `finish` at the normal end, or when dropped
/// (the client went away, or the answer ended early). Tool steps in between are not saved.
pub struct TurnMemory {
    state: Arc<crate::state::AppState>,
    chat: Option<String>,
}

impl TurnMemory {
    pub fn new(state: Arc<crate::state::AppState>, ctx: &PreparedChatContext) -> Self {
        // A provider's chat has no KV here to save
        Self { state, chat: ctx.chat_id.clone().filter(|_| ctx.provider.is_none()) }
    }

    /// Saves now, before anything that may unload the model (`keep_alive: 0`)
    pub async fn finish(mut self) {
        if let Some(chat) = self.chat.take().filter(|chat| !cluaiz_agents::memory::is_external(chat)) {
            self.state.host.save_session_kv(&chat).await;
        }
    }
}

impl Drop for TurnMemory {
    fn drop(&mut self) {
        if let Some(chat) = self.chat.take().filter(|chat| !cluaiz_agents::memory::is_external(chat)) {
            let state = Arc::clone(&self.state);
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move { state.host.save_session_kv(&chat).await });
            }
        }
    }
}

impl PreparedChatContext {
    /// The report of this turn's last generation.
    pub async fn last_context(&self) -> Option<cluaiz_runtime::ContextReport> {
        match &self.provider {
            Some(run) => run.last_report().await,
            None => self.local_context.lock().await.clone(),
        }
    }

    /// `keep_alive: 0` unloads the loaded model; a provider's chat loaded none
    pub async fn unload_after(&self, host: &cluaiz_runtime::EngineHost) {
        if self.provider.is_none() {
            host.unload_model().await;
        }
    }
}

/// Field of a media pivot that marks the final answer without tools (`ToolTurns::final_answer`)
pub const FINAL_ANSWER_PIVOT: &str = "final_answer";

pub(super) fn value_is_final_answer(pivot: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot))
        .is_ok_and(|value| value[FINAL_ANSWER_PIVOT] == true)
}

pub(super) fn is_final_answer_pivot(pivot: Option<&str>) -> bool {
    pivot.is_some_and(value_is_final_answer)
}

/// The start prompt without its function schemas and `tool_choice`
pub(super) fn without_tools(prompt: &str) -> String {
    let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(prompt) else {
        return prompt.to_string();
    };
    if let Some(fields) = envelope.as_object_mut() {
        fields.remove("tools");
        fields.remove("tool_choice");
    }
    envelope.to_string()
}

/// The functions of tools loaded in this answer, carried by a media pivot (`ToolTurns::media_pivot`)
pub(super) fn loaded_functions(pivot: &serde_json::Value) -> Vec<serde_json::Value> {
    pivot
        .get(super::super::tool_turns::MEDIA_PIVOT_TOOLS)
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `tools` after the request's own: the functions of tools loaded in this answer (no repeats)
pub(super) fn add_loaded_functions(tools: Option<&serde_json::Value>, loaded: Vec<serde_json::Value>) -> Option<serde_json::Value> {
    let own = tools.and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    if loaded.is_empty() {
        return tools.cloned();
    }
    Some(serde_json::Value::Array(super::super::tool_turns::unique_functions([own, loaded].concat())))
}

/// A provider's start prompt with the functions of tools loaded in this answer added to its tools
pub(super) fn with_loaded_functions(prompt: &str, pivot: Option<&str>) -> String {
    let loaded = pivot
        .and_then(|pivot| serde_json::from_str::<serde_json::Value>(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot)).ok())
        .map(|pivot| loaded_functions(&pivot))
        .unwrap_or_default();
    if loaded.is_empty() {
        return prompt.to_string();
    }
    let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(prompt) else {
        return prompt.to_string();
    };
    if let Some(tools) = add_loaded_functions(envelope.get("tools"), loaded) {
        envelope["tools"] = tools;
    }
    envelope.to_string()
}

/// Regenerate full multimodal context; text-only KV pivot reuse cannot represent media embeddings.
pub fn media_continuation(
    prepared: &cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>,
    pivot: Option<&str>,
) -> anyhow::Result<cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>> {
    use anyhow::Context;
    let mut continued = prepared.clone();
    if let Some(pivot) = pivot {
        // `tool_choice` ("required", a named function) is for the request's first answer, as on
        // the text path (`ToolTurns::continuation`): kept, every step was forced to call again
        // until the repeat limit
        continued.tool_choice = None;
        // The final answer at the step or repeat limit (`ToolTurns::final_answer`) offers no tools
        if value_is_final_answer(pivot) {
            continued.tools = None;
        }
        let value: serde_json::Value =
            serde_json::from_str(pivot.strip_prefix("[PIVOT_CONTINUE]").unwrap_or(pivot))?;
        // A tool loaded with `load_tool` in this answer can be called in the next step, as on the
        // text path (`ToolTurns::continuation`); the final answer above has no tools
        if !value_is_final_answer(pivot) {
            continued.tools = add_loaded_functions(continued.tools.as_ref(), loaded_functions(&value));
        }
        let text = value
            .get("pivot_prompt")
            .and_then(|value| value.as_str())
            .context("Missing media tool continuation prompt")?;
        continued
            .messages
            .last_mut()
            .context("Media continuation has no messages")?
            .content
            .push(cluaiz_core::media::PreparedPart::Text {
                text: format!("\n{text}"),
            });
    }
    Ok(continued)
}

/// Puts `block` in front of a message's text (as a first text part for multi-part content)
/// `stream_options.include_usage` as OpenAI defines it: only `true` asks for the usage chunk
pub(super) fn wants_usage(stream_options: Option<&serde_json::Value>) -> bool {
    stream_options
        .and_then(|options| options.get("include_usage"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

/// The `context_report` of a request: the tools chosen at the start and the tool meta-tool
/// calls made while answering
pub fn context_report(ctx: &PreparedChatContext, tool_events: &[serde_json::Value]) -> serde_json::Value {
    let mut tools = ctx.tools_report.clone();
    tools["events"] = serde_json::Value::Array(tool_events.to_vec());
    let report = json!({ "tools": tools, "plan": ctx.plan_report, "timing": ctx.timing });
    // Kept with the chat for GET /v1/chat/{id}/context/report/{request_id}
    if let Some(chat) = &ctx.chat_id {
        context_plan::remember(chat, &ctx.request_id, &report);
    }
    report
}

/// A tool meta-tool call for the report
pub fn tool_event(name: &str, payload: &str, result: &str) -> serde_json::Value {
    let args: serde_json::Value = serde_json::from_str(payload).unwrap_or_default();
    json!({
        "op": name,
        "target": args.get("id").or_else(|| args.get("query")).cloned(),
        "result_tokens": cluaiz_agents::tool_search::tokens(result.len()),
        "ok": !result.starts_with("No ") && !result.contains("does not fit") && !result.contains("needs about"),
    })
}

/// What the Engine added to the turn that just ended (its block and tool steps), the pinned notes
/// of the system prompt and the project items sent whole, so the next request renders the same
pub(super) fn add_turn(ledger: &mut cluaiz_agents::ChatLedger, ctx: &PreparedChatContext, key: &str, steps: Vec<cluaiz_agents::RecordedStep>) {
    ledger.set_turn(cluaiz_agents::TurnRecord { key: key.to_string(), block: ctx.tool_hint.clone(), steps });
    ledger.notes = Some(ctx.z0_note_ids.clone());
    for automation in &ctx.extension_tools {
        if !ledger.offered_automations.contains(&automation.tool) {
            ledger.offered_automations.push(automation.tool.clone());
        }
    }
    for item in &ctx.project_sent {
        if !ledger.project_sent.contains(item) {
            ledger.project_sent.push(item.clone());
        }
    }
}

/// Only an identified session can own interrupted work. Two unrelated clients
/// can share the same opening message, which keys the anonymous RAM ledger.
pub fn record_interruption(ctx: &PreparedChatContext, steps: Vec<cluaiz_agents::RecordedStep>, tool_events: &[serde_json::Value]) {
    let Some((chat, key)) = &ctx.ledger_turn else { return };
    if steps.is_empty() {
        return;
    }
    let record = cluaiz_agents::TurnRecord { key: key.clone(), block: ctx.tool_hint.clone(), steps };
    super::super::ingest_events::save_interruption(chat, record, tool_events, ctx.plan_report.get("compaction"), ctx.message_count, &ctx.resolved_model_name);
    super::super::recall::refresh_later(chat);
}

/// Records what the Engine added to the turn that just ended. Returns, for a chat the app keeps
/// (external storage), every event this request added, for the app to store. `no_answer`: why there is no
/// text, when there is none (`ingest_events::ingest`).
pub fn record_turn(
    state: &Arc<AppState>,
    ctx: &PreparedChatContext,
    steps: Vec<cluaiz_agents::RecordedStep>,
    answer: &str,
    no_answer: &str,
    tool_events: &[serde_json::Value],
) -> Option<serde_json::Value> {
    let Some((chat, key)) = &ctx.ledger_turn else {
        if let Some((conversation, key)) = &ctx.live_turn {
            let mut ledger = super::super::live_ledger::get(*conversation).unwrap_or_default();
            add_turn(&mut ledger, ctx, key, steps);
            super::super::live_ledger::put(*conversation, ledger);
        }
        return None;
    };
    let previous = super::super::ingest_events::interrupted_steps(chat, &cluaiz_agents::ChatLedger::get(chat), key, ctx.message_count);
    super::super::ingest_events::ingest(chat, &steps, tool_events, ctx.plan_report.get("compaction"), Some(answer), ctx.message_count, &ctx.resolved_model_name, no_answer);
    let steps = super::super::ingest_events::combine_steps(previous, steps);
    // The Chat Map with this turn, ready for the next request
    super::super::recall::refresh_later(chat);
    let external = cluaiz_agents::memory::is_external(chat);
    // Idle-time card for this turn, written by the model while its KV is still hot (for an
    // external chat too: the card is an event in RAM and goes to the app with the next answer)
    if let (Some(model_path), false) = (&ctx.active_model_path, answer.trim().is_empty()) {
        if let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(&ctx.json_prompt) {
            if let Some(messages) = envelope.get_mut("messages").and_then(serde_json::Value::as_array_mut) {
                // The conversation as the next turn will render it: this turn's tool steps (put
                // back from the ledger), then the answer; so the next request reuses this KV
                for (role, content) in super::super::tool_turns::step_messages(&steps, ctx.tool_role) {
                    messages.push(json!({ "role": role, "content": content }));
                }
                messages.push(json!({ "role": "assistant", "content": answer }));
                super::super::background::enqueue(
                    state,
                    super::super::background::EnrichJob {
                        chat: chat.clone(),
                        envelope,
                        user_pos: ctx.message_count.saturating_sub(1),
                        answer_pos: ctx.message_count,
                        model_path: Some(model_path.clone()),
                        settings: Some(ctx.request_settings.clone()),
                        cold: false,
                        episode: None,
                        external,
                    },
                );
            }
        }
    }
    let mut ledger = cluaiz_agents::ChatLedger::get(chat);
    add_turn(&mut ledger, ctx, key, steps);
    ledger.bindings = cluaiz_agents::SessionToolManager::get_session_tools(chat);
    cluaiz_agents::ChatLedger::put(chat, ledger);
    // Every event the app has not had: this request's and answer's, and those added since the
    // last answer (an idle-time card, a note)
    external.then(|| json!(cluaiz_agents::memory::external::mem_store().undelivered(chat)))
}
