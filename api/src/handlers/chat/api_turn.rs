//! The API chat's part of an agent turn (`cluaiz_agents::turn`), for streaming and non-streaming
//! requests alike: generation through the prepared context (the first dispatch, then a prompt
//! continuation with the tool steps), the Engine's tools (meta tools, skills, plugins, MCP) with the
//! approval gate, and the SSE chunks a streaming client sees.

use super::preflight::PreparedChatContext;
use super::stoppable;
use super::tool_parser;
use super::types::{ExternalChatRequest, ACTIVE_STREAMS, DEFAULT_MAX_TOKENS};
use crate::state::AppState;
use chrono::Utc;
use cluaiz_agents::turn::{CallRun, Generated, ToolCall};
use cluaiz_runtime::HostResponse;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

/// Default maximum generations in one API turn (`0` = unlimited, guarded by repeat detection)
pub const MAX_STEPS: usize = 100;

/// Resolves the step limit for an API turn (`request.max_steps`, defaulting to [`MAX_STEPS`])
pub fn max_steps_for(request: &ExternalChatRequest) -> usize {
    request.max_steps.unwrap_or(MAX_STEPS)
}

pub struct ApiTurn<'a> {
    state: Arc<AppState>,
    ctx: &'a PreparedChatContext,
    request: &'a ExternalChatRequest,
    session_id: Option<String>,
    /// The first generation, dispatched by the handler before the turn
    first: Option<HostResponse>,
    /// SSE `data:` payloads for a streaming client; None for a non-streaming request
    sink: Option<UnboundedSender<String>>,
    pub tool_turns: super::tool_turns::ToolTurns,
    pub tool_events: Vec<Value>,
    /// A tool the last call unloaded: its earlier load result becomes a short note
    unloaded: Option<String>,
    /// The engine's error that ended the turn (message, error type)
    pub error: Option<(String, &'static str)>,
    /// The client-run call that ended the turn, as OpenAI `tool_calls`
    pub client_call: Option<Value>,
    /// The raw text of the last generation (non-streaming separates its reasoning)
    pub last_raw: String,
    // Streaming display state
    think_filter: cluaiz_models::StreamingReasoningFilter,
    call_text_guard: tool_parser::ToolCallTextGuard,
    /// A spoken turn: finds the text that is certain to be answer. `visible_answer` is then what it heard
    listener: Option<super::listener::Listener>,
    /// Then leaves out calls the model wrote as text
    written_calls: super::written_calls::WrittenCalls,
    /// The answer as the client sees it (logged in the chat's event log)
    pub visible_answer: String,
    pub token_count: usize,
    pub reasoning_tokens: usize,
    pub first_token_ms: u128,
    /// The project's items the chat has whole (this message's and earlier ones'): a glob rule of
    /// a file a tool touched is added to its result only when it is not one of them
    project_sent: Vec<String>,
    /// A confirmation went unanswered: nobody is there, so this turn asks no more and waits no more
    nobody_answered: bool,
    /// `tool_choice: "none"`: no call is read from the answer. llama-server then parses no calls,
    /// so a `<tool_call>` the model writes anyway stays answer text, not a client call
    pub calls_off: bool,
    /// The next generation is the last one, without tools (see `prepare_final_answer`)
    final_answer: bool,
    /// The client's token limit (`max_completion_tokens` / `max_tokens`) as one budget for the
    /// whole turn: each step gets only what is left. None when the client sent no limit
    budget: Option<usize>,
    /// Tokens generated in all finished steps, call text included (counted against `budget`; usage
    /// reports it, `token_count` counts only the shown tokens). See [`ApiTurn::settle`]
    pub generated: usize,
    /// Tokens streamed in the current step (a lower bound when the engine report is missing)
    step_tokens: usize,
    /// The current step is not yet in `generated`
    uncounted: bool,
    /// The budget ran out before the turn ended: the answer ends with finish_reason "length"
    pub budget_spent: bool,
}

impl<'a> ApiTurn<'a> {
    pub fn new(
        state: Arc<AppState>,
        ctx: &'a PreparedChatContext,
        request: &'a ExternalChatRequest,
        first: HostResponse,
        sink: Option<UnboundedSender<String>>,
    ) -> Self {
        let mut tool_events = Vec::new();
        // A tool the Engine loaded before the model answered (auto_load) shows like a load_tool call
        if let Some(step) = &ctx.auto_loaded {
            let payload = json!({ "id": ctx.tools_report["auto_loaded"] }).to_string();
            tool_events.push(super::preflight::tool_event(cluaiz_agents::LOAD_TOOL_NAME, &payload, &step.result));
        }
        let mut project_sent = ctx.ledger_turn.as_ref().map(|(chat, _)| cluaiz_agents::ChatLedger::get(chat).project_sent).unwrap_or_default();
        project_sent.extend(ctx.project_sent.iter().cloned());
        Self {
            project_sent,
            nobody_answered: false,
            calls_off: request.tool_choice_mode().is_ok_and(|choice| choice.mode == "none"),
            final_answer: false,
            state,
            ctx,
            request,
            session_id: request.session_id.clone(),
            first: Some(first),
            sink,
            tool_turns: super::tool_turns::ToolTurns::start(ctx),
            tool_events,
            unloaded: None,
            error: None,
            client_call: None,
            last_raw: String::new(),
            think_filter: cluaiz_models::StreamingReasoningFilter::new(
                ctx.dyn_think_start.clone(),
                ctx.dyn_think_end.clone(),
                // The engine sends the start tag itself when the rendered prompt opened the block
                false,
                // Thinking off with known tags still reads them: a model that thinks anyway
                // has its thinking shown apart, not mixed into the answer
                ctx.active_think_mode == "off" && ctx.dyn_think_start.is_none() && ctx.dyn_think_end.is_none(),
            ),
            call_text_guard: tool_parser::ToolCallTextGuard::default(),
            listener: request.turn_text.is_some().then(|| {
                let (start, end) = (ctx.dyn_think_start.as_deref(), ctx.dyn_think_end.as_deref());
                super::listener::Listener::new(start, end, ctx.active_think_mode != "off")
            }),
            written_calls: {
                let (names, made) = request.turn_text.as_ref().map_or((&[][..], &[][..]), |text| (&text.names, &text.made));
                super::written_calls::WrittenCalls::new(names, made)
            },
            visible_answer: String::new(),
            token_count: 0,
            reasoning_tokens: 0,
            first_token_ms: 0,
            budget: request.answer_limit().and(ctx.validated_max_tokens),
            generated: 0,
            step_tokens: 0,
            uncounted: true,
            budget_spent: false,
        }
    }

    fn streaming(&self) -> bool {
        self.sink.is_some()
    }

    /// Sends one SSE payload (streaming only)
    fn send(&self, data: Value) {
        if let Some(sink) = &self.sink {
            let _ = sink.send(data.to_string());
        }
    }

    /// Gives a spoken turn the answer text that is certain
    fn tell(&mut self, text: String) {
        if let Some(to) = self.request.turn_text.as_ref().filter(|_| !text.is_empty()) {
            self.visible_answer.push_str(&text);
            to.send(text);
        }
    }

    /// The model has ended: a spoken turn gets the text that was held until now, unless it was stopped
    pub fn finish_listener(&mut self) {
        let stopped = self.request.turn_cancel.as_ref().is_some_and(|flag| flag.load(Ordering::Acquire));
        if let Some(rest) = self.listener.as_mut().map(|l| l.finish(stopped)) {
            let rest = self.written_calls.push(&rest) + &self.written_calls.finish();
            self.tell(rest);
        }
    }

    fn chunk(&self, model: Option<&str>, choices: Value) -> Value {
        json!({
            "id": self.ctx.request_id.clone(),
            "object": "chat.completion.chunk",
            "created": Utc::now().timestamp(),
            "model": model.map(str::to_owned).unwrap_or_else(|| self.ctx.resolved_model_name.clone()),
            "choices": choices
        })
    }

    /// Whether the client asked to skip the reasoning (chat.skip_reasoning)
    pub fn skip_reasoning(&self) -> bool {
        ACTIVE_STREAMS
            .read()
            .ok()
            .and_then(|lock| lock.get(&self.ctx.request_id).map(|s| s.skip_reasoning.load(Ordering::Relaxed)))
            .unwrap_or(false)
    }

    /// The text the think filter and the call guard still hold, sent as the last delta
    pub fn flush(&mut self) {
        let should_skip = self.skip_reasoning();
        let (final_content, final_reasoning) = self.think_filter.flush_final();
        // Held text that never became a complete tool call is shown as answer text.
        let final_content = match (self.call_text_guard.flush(), final_content) {
            (Some(held), Some(rest)) => Some(held + &rest),
            (held, rest) => held.or(rest),
        };
        if !should_skip && final_reasoning.is_some() {
            self.reasoning_tokens += 1;
        }
        if final_content.is_some() || (!should_skip && final_reasoning.is_some()) {
            let mut delta = serde_json::Map::new();
            if let Some(c) = final_content {
                self.visible_answer.push_str(&c);
                delta.insert("content".to_string(), Value::String(c));
            }
            if let Some(r) = final_reasoning {
                if !should_skip {
                    delta.insert("reasoning_content".to_string(), Value::String(r));
                }
            }
            self.send(self.chunk(None, json!([{ "delta": delta }])));
        }
    }

    /// A generation that ends with `call` (found in `answer`, its part outside thinking): `said`
    /// is the whole text before the call
    fn answer_with_calls(&mut self, text: String, answer: &str, calls: Vec<tool_parser::ExtractedToolCall>) -> Generated {
        self.call_text_guard.clear();
        if let Some(before) = self.listener.as_mut().map(|l| l.called()) {
            let before = self.written_calls.push(&before) + &self.written_calls.finish();
            self.written_calls.called(false);
            // The sentence before a call is spoken now, not when the call was answered: a line ends it
            self.tell(before);
            if self.visible_answer.chars().last().is_some_and(|c| c != '\n') {
                self.tell("\n".into());
            }
        }
        let open = cluaiz_core::tool_calls::OPEN;
        let call_text = answer.find(open).map_or("", |at| &answer[at..]);
        let at = text.rfind(call_text).filter(|_| !call_text.is_empty()).or_else(|| text.rfind(open)).unwrap_or(text.len());
        let said = text[..at].to_owned();
        self.last_raw = text;
        Generated::Answer {
            said,
            calls: calls.into_iter().map(|call| ToolCall { name: call.raw_fn_name, arguments: call.payload_str, raw: call.raw_json }).collect(),
        }
    }

    /// Calls that the model wrote as text in a spoken turn and that are made (`written_calls`). From here on
    /// they are like the calls it makes properly, with the same approval
    fn take_written_calls(&mut self, answer: &str) -> Option<Vec<tool_parser::ExtractedToolCall>> {
        let own = self.request.turn_tools.as_ref().filter(|_| !self.calls_off)?;
        let mut calls = self.written_calls.read(answer, &own.schemas, &self.ctx.json_prompt);
        if calls.is_empty() {
            return None;
        }
        tracing::info!("[API] The model wrote {} call(s) as text; they are made", calls.len());
        let data = self.ctx.provider.as_ref().and_then(|run| crate::providers::unsigned_call_data(&run.target));
        for call in &mut calls {
            call.raw_json = cluaiz_core::tool_calls::call_with(&call.raw_fn_name, &call.payload_str, data.as_ref());
        }
        let before = self.listener.as_mut().map(|l| l.called()).unwrap_or_default();
        let before = self.written_calls.push(&before);
        self.written_calls.called(true);
        self.tell(before);
        Some(calls)
    }

    /// Adds the last step to `generated`: the engine's own count (the native path does not stream
    /// a call's tokens), at least the tokens streamed. Called before the next step and at the end
    pub async fn settle(&mut self) {
        if !std::mem::take(&mut self.uncounted) {
            return;
        }
        let reported = self.ctx.last_context().await.map_or(0, |r| (r.n_tokens + r.shifted_tokens).saturating_sub(r.prompt_tokens));
        self.generated += reported.max(std::mem::take(&mut self.step_tokens));
        if self.budget.is_some_and(|budget| self.generated >= budget) {
            self.budget_spent = true;
        }
    }

    /// A generated token: shown as answer or reasoning text (streaming)
    fn show_token(&mut self, token: &str) {
        self.token_count += 1;
        if self.token_count == 1 {
            self.first_token_ms = self.ctx.start_time.elapsed().as_millis();
        }
        let should_skip = self.skip_reasoning();
        let (content, reasoning) = self.think_filter.process_token(token);
        if !should_skip && reasoning.is_some() {
            self.reasoning_tokens += 1;
        }
        if let Some(more) = self.listener.as_mut().map(|l| l.push(token)) {
            let more = self.written_calls.push(&more);
            self.tell(more);
        }
        if !self.streaming() {
            return;
        }
        let content = content.and_then(|c| self.call_text_guard.push(&c));
        if let Some(text) = &content {
            self.visible_answer.push_str(text);
        }
        let reasoning = if should_skip { None } else { reasoning };
        if content.is_some() || reasoning.is_some() {
            let mut delta = serde_json::Map::new();
            if let Some(c) = content {
                delta.insert("content".to_string(), Value::String(c));
            }
            if let Some(r) = reasoning {
                delta.insert("reasoning_content".to_string(), Value::String(r));
            }
            self.send(self.chunk(None, json!([{ "delta": delta }])));
        }
    }
}

impl cluaiz_agents::turn::Agent for ApiTurn<'_> {
    async fn generate(&mut self, step: usize) -> anyhow::Result<Generated> {
        let parallel = self.request.parallel_tool_calls == Some(true);
        let response = match self.first.take() {
            Some(first) => first,
            None => {
                // The next step renders the conversation with the calls made so far
                self.think_filter.reset_turn(false);
                self.settle().await;
                let max_tokens = match self.budget {
                    Some(budget) if self.generated >= budget => {
                        // Spent in earlier steps: the turn ends with the text so far (a call in it already ran)
                        tracing::info!("🧮 [API] Step {step}: the token limit ({budget}) is spent; ending the turn");
                        self.budget_spent = true;
                        self.last_raw = self.last_raw.split(cluaiz_core::tool_calls::OPEN).next().unwrap_or_default().to_owned();
                        return Ok(Generated::Answer { said: String::new(), calls: Vec::new() });
                    }
                    Some(budget) => budget - self.generated,
                    None => self.ctx.validated_max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
                };
                let prompt = if self.final_answer {
                    self.tool_turns.final_answer(self.ctx)
                } else {
                    tracing::info!("🔄 [API] Step {step}: generating again with the tool result");
                    self.tool_turns.continuation(self.ctx)
                };
                let prompt = match &self.request.turn_tools {
                    Some(own) => own.with_effort(prompt),
                    None => prompt,
                };
                let response = self.ctx
                    .dispatch(&self.state.host, Some(&prompt), max_tokens)
                    .await;
                self.uncounted = true;
                response
            }
        };
        let mut rx = match response {
            HostResponse::TokenStream(rx) => rx,
            HostResponse::Completed(text) => {
                self.show_token(&text);
                self.last_raw = text.clone();
                return Ok(Generated::Answer { said: text, calls: Vec::new() });
            }
            HostResponse::Error(error) => {
                self.error = Some((error.clone(), error_kind(self.ctx, &error)));
                anyhow::bail!(error);
            }
        };
        let mut text = String::new();
        // Calls are read from the answer only: a call written inside thinking is the model's
        // thinking, not a call (the engine closes thinking left open, so the call comes again)
        let mut answer_filter = cluaiz_models::StreamingReasoningFilter::new(
            self.ctx.dyn_think_start.clone(),
            self.ctx.dyn_think_end.clone(),
            false,
            self.ctx.active_think_mode == "off" && self.ctx.dyn_think_start.is_none() && self.ctx.dyn_think_end.is_none(),
        );
        let mut answer = String::new();
        while let Some(token) = rx.recv().await {
            if self.ctx.cancel_signal.load(Ordering::Relaxed) {
                tracing::info!("🛑 [StreamControl] Stopping '{}' on the user's cancel", self.ctx.request_id);
                self.last_raw = text.clone();
                return Ok(Generated::Stopped { said: text });
            }
            if token.trim() == "[DONE]" {
                break;
            }
            if let Some(error) = cluaiz_runtime::stream_error(&token) {
                self.error = Some((error.to_owned(), error_kind(self.ctx, error)));
                anyhow::bail!(error.to_owned());
            }
            text.push_str(&token);
            self.step_tokens += 1;
            if let (Some(content), _) = answer_filter.process_token(&token) {
                answer.push_str(&content);
            }
            // With `parallel_tool_calls` the answer may hold more calls: it is read to its end
            if let Some(call) = tool_parser::extract_tool_call(&answer).filter(|_| !self.calls_off && !parallel) {
                // The call is complete: stop generating now (the worker stops at its next token),
                // instead of after the tool ran or its approval was answered
                rx.close();
                return Ok(self.answer_with_calls(text, &answer, vec![call]));
            }
            self.show_token(&token);
        }
        // The filter may still hold the end of the answer (a tag can span tokens)
        if let (Some(content), _) = answer_filter.flush_final() {
            answer.push_str(&content);
        }
        let calls = match parallel {
            true => tool_parser::extract_tool_calls(&answer),
            false => tool_parser::extract_tool_call(&answer).into_iter().collect(),
        };
        if !calls.is_empty() && !self.calls_off {
            return Ok(self.answer_with_calls(text, &answer, calls));
        }
        if let Some(calls) = self.take_written_calls(&answer) {
            return Ok(self.answer_with_calls(text, &answer, calls));
        }
        self.last_raw = text.clone();
        Ok(Generated::Answer { said: text, calls: Vec::new() })
    }

    async fn call(&mut self, call: &ToolCall) -> CallRun {
        let (ctx, request) = (self.ctx, self.request);
        let session_id = self.session_id.clone();
        let raw_fn_name = call.name.as_str();
        let payload_str = call.arguments.clone();

        // A function the client runs itself: the call goes back as OpenAI `tool_calls`, after the
        // answer's earlier client calls (`parallel_tool_calls`)
        if ctx.client_tools.iter().any(|name| name == raw_fn_name) {
            let calls = self.client_call.get_or_insert_with(|| json!([]));
            let index = calls.as_array().map_or(0, Vec::len);
            // With what its provider must get back (Gemini 3's thought signature)
            let call = crate::providers::client_tool_call(ctx.provider.as_ref().map(|run| &run.target), &call.raw, raw_fn_name, &payload_str, format!("call_{}_{index}", Utc::now().timestamp_millis()));
            if let Some(list) = calls.as_array_mut() {
                list.push(call.clone());
            }
            let mut indexed = call;
            indexed["index"] = json!(index);
            self.send(self.chunk(None, json!([{ "index": 0, "delta": { "tool_calls": [indexed] } }])));
            return CallRun::Client;
        }

        if let Some(refused) = request.turn_tools.as_ref().and_then(|own| own.refuses(raw_fn_name)) {
            return CallRun::Done(refused);
        }
        // A function Engine code gave this turn
        let own = request.turn_tools.clone().filter(|own| own.has(raw_fn_name));
        // A saved automation offered in this turn: it runs in Automation, after the chat's own approval
        let extension = ctx.extension_tools.iter().find(|t| t.function == raw_fn_name && own.is_none()).cloned();
        // One of the session's agents, given a task by the model
        let agent_call = ctx.agent_tool && raw_fn_name == super::agent_tool::AGENT_RUN_TOOL && extension.is_none();

        // find_tools / load_tool / unload_tool, memory and project reads are answered by the Engine
        // itself; a tool called by its id before it was loaded is answered as load_tool
        let implicit_load = extension.is_none() && own.is_none() && !agent_call && super::tool_turns::needs_load(ctx, &self.tool_turns, session_id.as_deref(), raw_fn_name);
        let is_meta_tool = !agent_call && own.is_none() && (implicit_load
            || (ctx.tool_load_room.is_some() && cluaiz_agents::ToolSearch::is_meta_tool(raw_fn_name))
            || ((ctx.memory_tools || raw_fn_name == super::recall::TASK_UPDATE_TOOL)
                && ctx.ledger_turn.is_some()
                && super::recall::is_memory_tool(raw_fn_name))
            || (ctx.project_read && raw_fn_name == cluaiz_agents::workspace::READ_ITEM));
        let (meta_name, meta_payload) = if implicit_load {
            (cluaiz_agents::LOAD_TOOL_NAME, json!({"id": raw_fn_name, "implicit": true}).to_string())
        } else {
            (raw_fn_name, payload_str.clone())
        };
        // One of the project's saved APIs, called without the http-request plugin
        let mut saved_api = None;
        if let (true, Some(workspace)) = (own.is_none() && ctx.api_call && raw_fn_name == cluaiz_agents::workspace::source_call::CALL_API, &ctx.project) {
            let input = serde_json::from_str::<Value>(&payload_str).unwrap_or(Value::Null);
            if let Err(why) = workspace.sources.may_call(&input) {
                return CallRun::Done(format!("{raw_fn_name}: {why}"));
            }
            saved_api = Some(input);
        }
        let resolved_target = if is_meta_tool || own.is_some() || extension.is_some() || agent_call || saved_api.is_some() {
            None
        } else if let Some(ref sid) = session_id {
            cluaiz_agents::ToolsEngine::resolve_function_target_for_session(sid, raw_fn_name)
                .or_else(|| cluaiz_agents::ToolsEngine::resolve_function_target(raw_fn_name, &[]))
        } else {
            cluaiz_agents::ToolsEngine::resolve_function_target(raw_fn_name, &[])
        };
        let (comp_type, comp_name, tool_sub_func) = if let Some(automation) = &extension {
            ("automation".to_string(), automation.tool.clone(), None)
        } else if own.is_some() {
            ("engine".to_string(), raw_fn_name.to_string(), None)
        } else if agent_call {
            ("agent".to_string(), raw_fn_name.to_string(), None)
        } else if saved_api.is_some() {
            // Shown and approved as the plugin's call
            ("plugin".to_string(), "http-request".to_string(), Some(raw_fn_name.to_string()))
        } else if is_meta_tool {
            ("tools".to_string(), raw_fn_name.to_string(), None)
        } else if let Some(target) = resolved_target {
            (target.category, target.component_id, target.sub_function)
        } else {
            ("plugin".to_string(), raw_fn_name.to_string(), None)
        };
        // A function named like its skill is a call of that function, and the script is told which one
        let tool_sub_func = tool_sub_func.or_else(|| (comp_type == "skill").then(|| cluaiz_agents::ToolsEngine::function_named_like_skill(&comp_name)).flatten());
        // Else the model called the skill itself, whose instructions it has when it is loaded: the user
        // is not asked for it
        if comp_type == "skill" && tool_sub_func.is_none() && super::tool_turns::is_loaded(ctx, &self.tool_turns, session_id.as_deref(), &comp_name) {
            return CallRun::Done(cluaiz_core::prompts::render("tools.guidance_only", &[("tool", &comp_name)]));
        }
        let database = if cluaiz_agents::mcp::database::protected(&comp_type,&comp_name) {
            let Some(session) = ctx.chat_id.as_deref() else { return CallRun::Done("Select a project session for SQL writes.".into()); };
            let Ok(scope) = cluaiz_agents::plugins::http::connection::Scope::chat(request.caller_user.as_deref(),session) else {
                return CallRun::Done("SQL write connection is unavailable in this project session.".into());
            };
            let input = serde_json::from_str::<Value>(&payload_str).unwrap_or(Value::Null);
            let Ok(call) = cluaiz_agents::mcp::database::Call::prepare(scope,&comp_name,tool_sub_func.as_deref(),input) else {
                return CallRun::Done("Enable and configure the SQL write connector for this project.".into());
            };
            Some(call)
        } else { None };
        let api_input = (comp_type == "plugin" && comp_name == "http-request")
            .then(|| serde_json::from_str::<Value>(&payload_str).unwrap_or(Value::Null));
        use cluaiz_agents::plugins::http;
        let scope = if api_input.as_ref().is_some_and(http::needs_project) {
            let Some(session) = ctx.chat_id.as_deref() else {
                return CallRun::Done("Select a project session for this connection.".into());
            };
            let Ok(scope) = http::connection::Scope::chat(request.caller_user.as_deref(),session) else {
                return CallRun::Done("Connection unavailable in this session.".into());
            };
            Some(scope)
        } else { None };
        let display = if let Some(database) = &database { database.display().to_string() } else if let Some(input) = &api_input {
            if scope.is_some() && http::check(input,scope.as_ref()).is_err() {
                return CallRun::Done("Connection does not allow this request.".into());
            }
            let Ok(label) = http::description(input) else {
                return CallRun::Done("Invalid HTTP request. Use public inputs or a saved connection.".to_string());
            };
            json!({"request":label}).to_string()
        } else {
            own.as_ref().and_then(|own| own.shown(raw_fn_name, &payload_str)).unwrap_or_else(|| payload_str.clone())
        };
        let api_input = api_input.filter(cluaiz_agents::plugins::http::protected);
        let public_call_name = comp_name.clone();
        tracing::info!("Tool call: {} {} ({:?})", comp_type, public_call_name, tool_sub_func);

        let icon_svg = if self.streaming() { tool_icon(&comp_type, &comp_name) } else { None };
        let model = request.model.as_deref();
        // The OpenAI tool_calls delta, before the call runs
        self.send(self.chunk(model, json!([{
            "index": 0,
            "delta": { "tool_calls": [{
                "index": 0,
                "id": format!("call_{}", comp_name),
                "type": comp_type.clone(),
                "icon_svg": icon_svg.clone(),
                "function": {
                    "name": public_call_name.clone(),
                    "sub_function": tool_sub_func.clone(),
                    "arguments": display,
                    "icon_svg": icon_svg.clone()
                }
            }]}
        }])));

        let tool_start_time = std::time::Instant::now();
        let sec_mode = cluaiz_agents::ToolsEngine::get_tool(&comp_name)
            .ok()
            .flatten()
            .map(|t| t.security_mode)
            .unwrap_or(cluaiz_agents::SecurityMode::Inherit);

        // A call of its own function that cannot be done is answered before the user is asked for it
        let (own_asks, own_refused) = match &own {
            Some(own) => own.before(raw_fn_name, ctx.approval_mode, &payload_str).await,
            None => (None, None),
        };
        // Human-in-the-loop approval gate; searching other chats asks first (policy cross_chat: ask)
        let assessment = if database.is_some() {
            super::authorize::Assessment { requires_approval:true, capabilities:vec!["database:exact_write".into()] }
        } else if api_input.is_some() {
            super::authorize::Assessment { requires_approval: true, capabilities: vec!["http:exact".to_string()] }
        } else if let Some(automation) = &extension {
            // A strict chat asks before every automation; other modes keep the automation's own confirm rule
            super::authorize::Assessment { requires_approval: automation.confirm || ctx.approval_mode == "strict", capabilities: vec!["automation:run".to_string()] }
        } else if own.is_some() {
            super::authorize::Assessment { requires_approval: own_asks.is_some(), capabilities: vec![own_asks.unwrap_or("engine:own").to_string()] }
        } else if agent_call {
            // The agent's own tool calls ask for approval themselves; a strict chat asks first
            super::authorize::Assessment { requires_approval: ctx.approval_mode == "strict", capabilities: vec!["agent:run".to_string()] }
        } else if saved_api.is_some() {
            // A read without a key; writes and calls with a key are `http:exact` above
            let asks = ctx.approval_mode == "strict" && !super::authorize::granted(ctx.chat_id.as_deref(), &comp_name);
            super::authorize::Assessment { requires_approval: asks, capabilities: vec!["http:read".to_string()] }
        } else if is_meta_tool
            && super::recall::needs_cross_chat_approval(meta_name, &meta_payload, ctx.chat_id.as_deref())
        {
            super::authorize::Assessment { requires_approval: true, capabilities: vec!["memory:other_chats".to_string()] }
        } else {
            super::authorize::assess(&comp_type, &comp_name, tool_sub_func.as_deref(), is_meta_tool, ctx.chat_id.as_deref(), ctx.approval_mode)
        };
        let mut denial: Option<String> = None;
        if assessment.requires_approval && self.nobody_answered {
            let decision = Err(super::authorize::NOBODY_ANSWERED.to_string());
            self.tool_events.push(super::authorize::approval_event(&public_call_name, &decision));
            denial = decision.err();
        } else if assessment.requires_approval {
            let pending = if let Some(database) = &database {
                super::authorize::request_bound(&self.state,&comp_type,&public_call_name,&display,ctx.chat_id.as_deref(),
                    &json!({"chat":ctx.chat_id,"call":database.binding()})).await
            } else {
                super::authorize::request(&self.state,&comp_type,&public_call_name,&display,ctx.chat_id.as_deref()).await
            };
            self.send(self.chunk(model, json!([{
                "index": 0,
                "delta": { "permission_request": {
                    "request_id": pending.request_id.clone(),
                    "tool_name": public_call_name.clone(),
                    "category": comp_type.clone(),
                    "capabilities": assessment.capabilities,
                    "parameters": serde_json::from_str::<Value>(&display).unwrap_or(json!(display)),
                    "status": "pending_approval",
                    "timeout_seconds": super::authorize::APPROVAL_TIMEOUT_SECS
                }}
            }])));
            let decision = super::authorize::wait(&self.state, pending, &public_call_name, &ctx.cancel_signal).await;
            self.tool_events.push(super::authorize::approval_event(&public_call_name, &decision));
            self.nobody_answered = decision.as_ref().err().is_some_and(|reason| super::authorize::timed_out(reason));
            denial = decision.err();
        } else {
            self.send(self.chunk(model, json!([{
                "index": 0,
                "delta": { "tool_status": {
                    "id": format!("call_{}", comp_name),
                    "name": public_call_name.clone(),
                    "category": comp_type.clone(),
                    "status": "pending",
                    "message": "Authorized. Queued for execution."
                }}
            }])));
        }
        if ctx.cancel_signal.load(Ordering::Relaxed) {
            return CallRun::Stop;
        }

        let permission_granted = denial.is_none();
        let execution_result = if let Some(reason) = denial {
            super::authorize::denied_result(&reason)
        } else {
            self.send(self.chunk(model, json!([{
                "index": 0,
                "delta": { "tool_status": {
                    "id": format!("call_{}", comp_name),
                    "name": public_call_name.clone(),
                    "category": comp_type.clone(),
                    "status": "running",
                    "message": "Executing tool in background process"
                }}
            }])));
            let executed = if let Some(automation) = &extension {
                let (state, automation, input, chat) = (self.state.clone(), automation.clone(), payload_str.clone(), ctx.chat_id.clone());
                let asked_by = ctx.asked_by.clone();
                let run = async move { super::automations::run(&state, &automation, &input, chat.as_deref(), asked_by).await };
                let Some(ended) = stoppable::run(&ctx.cancel_signal, run).await else { return CallRun::Stop };
                ended.map_err(|e| anyhow::anyhow!(e))
            } else if let Some(refused) = own_refused {
                Ok(refused)
            } else if let Some(own) = &own {
                Ok((own.run)(raw_fn_name.to_string(), serde_json::from_str(&payload_str).unwrap_or(Value::Null)).await)
            } else if agent_call {
                let session = ctx.chat_id.clone().unwrap_or_default();
                let asking = ctx.resolved_model_name.clone();
                let text = super::agent_tool::run(self.state.clone(), session, asking, payload_str.clone(), Arc::clone(&ctx.cancel_signal)).await;
                self.tool_events.push(super::preflight::tool_event(raw_fn_name, &payload_str, &text));
                Ok(text)
            } else if is_meta_tool {
                let outcome = super::tool_turns::run_meta_tool(&self.state, ctx, &self.tool_turns, session_id.as_deref(), meta_name, &meta_payload).await;
                if meta_name == cluaiz_agents::LOAD_TOOL_NAME && outcome.text.contains("Loaded tool") {
                    if let Some(id) = serde_json::from_str::<Value>(&meta_payload)
                        .ok()
                        .and_then(|a| a.get("id").and_then(|v| v.as_str()).map(str::to_string))
                    {
                        self.tool_turns.add_loaded_tool(ctx, &id).await;
                    }
                }
                self.tool_events.push(super::preflight::tool_event(meta_name, &meta_payload, &outcome.text));
                self.unloaded = outcome.unloaded;
                Ok(outcome.text)
            } else {
                let (kind, name, function, input) = (comp_type.clone(), comp_name.clone(), tool_sub_func.clone(), payload_str.clone());
                let run = async move {
                    if let Some(database) = database {
                        database.execute().await.map(|result|cluaiz_agents::ToolsEngine::mcp_text_for_model(&result.to_string()))
                    } else if let Some(input) = saved_api {
                        http::call(input, scope).await.map(|answer| answer.to_string())
                    } else if let Some(input) = api_input {
                        http::execute_scoped(input,scope).await
                    } else {
                        cluaiz_agents::ToolsEngine::execute_tool_by_name(&kind, &name, function.as_deref(), &input)
                            .await
                            .map(|output| if kind == "mcp" { cluaiz_agents::ToolsEngine::mcp_text_for_model(&output) } else { output })
                    }
                };
                let Some(ended) = stoppable::run(&ctx.cancel_signal, run).await else { return CallRun::Stop };
                ended
            };
            match executed {
                Ok(text) => {
                    tracing::info!("✅ [API] Tool '{}' done ({} chars)", public_call_name, text.len());
                    text
                }
                Err(e) => {
                    tracing::error!("❌ [API] Tool '{}' failed: {}", public_call_name, e);
                    format!("Error executing {}: {}", public_call_name, e)
                }
            }
        };
        let latency_ms = tool_start_time.elapsed().as_secs_f64() * 1000.0;

        // A project file the tool read or changed: the project's glob rules for it come with the
        // result, once in the chat (as the terminal agent does for its file tools)
        let mut model_result = execution_result.clone();
        let mut rules_applied: Vec<(String, String)> = Vec::new();
        if let (Some(workspace), true) = (&ctx.project, permission_granted && !is_meta_tool && !execution_result.starts_with("Error executing")) {
            let files = super::project::files_of_call(workspace, &cluaiz_agents::ToolsEngine::workspace_dir(), &payload_str);
            let (text, applied) = super::project::glob_rules(workspace, &files, &mut self.project_sent);
            if !applied.is_empty() {
                model_result.push_str(&text);
                if let Some((chat, _)) = &ctx.ledger_turn {
                    let mut ledger = cluaiz_agents::ChatLedger::get(chat);
                    for key in self.project_sent.iter().filter(|key| key.starts_with("rule:")) {
                        if !ledger.project_sent.contains(key) {
                            ledger.project_sent.push(key.clone());
                        }
                    }
                    cluaiz_agents::ChatLedger::put(chat, ledger);
                }
                tracing::info!("📏 [Project] glob rules for {}: {:?}", public_call_name, applied);
            }
            rules_applied = applied;
        }

        if self.streaming() {
            let status_str = if !permission_granted {
                "denied"
            } else if execution_result.starts_with("Error executing") {
                "failed"
            } else {
                "completed"
            };
            let mut execution_logs = vec![format!("[ToolsEngine] Invoking {} '{}' (security: {:?})", comp_type, public_call_name, sec_mode)];
            if let Ok(val) = serde_json::from_str::<Value>(&execution_result) {
                if let Some(cmd) = val.get("command").and_then(|v| v.as_str()) {
                    execution_logs.push(format!("[Process] Command: {}", cmd));
                }
                if let Some(exit_code) = val.get("exit_code") {
                    execution_logs.push(format!("[Process] Exit Code: {}", exit_code));
                }
                if let Some(stdout) = val.get("stdout").and_then(|v| v.as_str()) {
                    if !stdout.trim().is_empty() {
                        execution_logs.push(format!("[Process] Output captured ({} bytes)", stdout.len()));
                    }
                }
            }
            execution_logs.push(format!("[ToolsEngine] Execution {} in {:.2}ms", status_str, latency_ms));
            self.send(self.chunk(model, json!([{
                "index": 0,
                "delta": { "tool_result": {
                    "id": format!("call_{}", comp_name),
                    "name": public_call_name,
                    "category": comp_type,
                    "icon_svg": icon_svg,
                    "status": status_str,
                    "security_mode": sec_mode.as_str(),
                    "latency_ms": ((latency_ms * 100.0).round() / 100.0),
                    "input_payload": serde_json::from_str::<Value>(&display).unwrap_or(json!(display)),
                    "output_result": serde_json::from_str::<Value>(&execution_result).unwrap_or(json!(&execution_result)),
                    "logs": execution_logs,
                    "result": execution_result.clone(),
                    "rules": rules_applied.iter().map(|(name, path)| json!({ "name": name, "path": path })).collect::<Vec<_>>()
                }}
            }])));
        }
        CallRun::Done(model_result)
    }

    fn record_answer(&mut self, _said: &str, _calls: &[ToolCall]) {
        // The continuation renders each call from its raw text with its result (record_result)
    }

    fn record_result(&mut self, call: &ToolCall, result: &str) {
        // The call and its result join the conversation once; the next step renders it again. An
        // unloaded tool's earlier load result in this answer becomes a short note.
        if let Some(id) = self.unloaded.take() {
            self.tool_turns.tombstone(&id);
        }
        self.tool_turns.push(&call.raw, &call.name, result);
    }

    fn record_correction(&mut self, _said: &str, _note: &str) -> bool {
        // The continuation holds tool steps only; an unreadable call here comes back to the model
        // as the result of a call (see `call`), so the API turn makes no corrections of its own
        false
    }

    fn stopped(&self) -> bool {
        self.ctx.cancel_signal.load(Ordering::Relaxed)
            || self.sink.as_ref().is_some_and(|sink| sink.is_closed())
    }

    /// At the step or repeat limit (`cluaiz_agents::turn::run`): the model is asked once more with
    /// `ToolTurns::final_answer` (no tools, `agent.final_answer`), and that reply is the answer. Not
    /// when the client sent its own functions: it gets the calls as before.
    fn prepare_final_answer(&mut self) -> bool {
        let id = &self.ctx.request_id;
        let max_steps = max_steps_for(self.request);
        if !self.ctx.client_tools.is_empty() {
            tracing::info!("🔁 [API] Turn '{}' stopped at step/repeat limit (max_steps={})", id, max_steps);
            return false;
        }
        tracing::info!("🧾 [API] Turn '{}' stopped at step/repeat limit (max_steps={}): asking once more for a final answer without tools", id, max_steps);
        self.final_answer = true;
        true
    }
}

/// The tool's SVG icon from its package folder
fn tool_icon(comp_type: &str, comp_name: &str) -> Option<String> {
    let env = cluaiz_core::EnvironmentManager::current();
    let tool_dir = match comp_type {
        "skill" => env.skills_dir().join(comp_name),
        "plugin" => env.plugins_dir().join(comp_name),
        "mcp" => env.mcp_dir().join(comp_name),
        _ => env.tools_dir().join(comp_name),
    };
    [tool_dir.join("assets").join("icon.svg"), tool_dir.join("icon.svg")]
        .into_iter()
        .find(|p| p.exists())
        .and_then(|p| std::fs::read_to_string(p).ok())
}

/// The API error type of a failed generation: a provider's own errors are `provider_error`
/// (a full context stays `exceed_context_size_error`), the Engine's as `engine_error_type` says
fn error_kind(ctx: &super::preflight::PreparedChatContext, error: &str) -> &'static str {
    match &ctx.provider {
        Some(_) if error.contains(crate::providers::CONTEXT_FULL) => "exceed_context_size_error",
        Some(_) => "provider_error",
        None => super::types::engine_error_type(error),
    }
}
