//! `agent`: a model that calls tools for several rounds before it answers
//! (docs/automation/steps/agent.md). Automation runs the rounds itself: the model gets the tools'
//! schemas, and every call it makes is run as the automation (its permissions apply), recorded, and
//! given back to it. At `max_turns` or when `stop_when` holds, it is asked for its final answer.
//! An `ask` step with `tools` runs the same rounds, at most [`ASK_ROUNDS`] of them.
//!
//! Both model steps share the start of the conversation here: the step's chat (`session`) and the
//! files sent with the step's message (`attachments`).

use super::kinds::{check_answer, tool_allowed, tool_output, tools_call_params, KindOut, STEP_INSTRUCTIONS};
use super::step::cancellable;
use super::{RunState, Runner, Stop};
use crate::error::{AutomationError, Kind};
use crate::host::{AskAnswer, AskRequest, ChatEnd, NodeInfo};
use crate::validate::uses::{untrusted_with_tools, ToolName};
use crate::{permissions, refs};
use serde_json::{json, Map, Value};
use std::time::Instant;

const DEFAULT_TURNS: u64 = 10;
const MAX_TURNS: u64 = 50;
/// Rounds of tool calls one `ask` allows (docs/automation/steps/ask.md#tools-inside-ask)
pub(super) const ASK_ROUNDS: u64 = 3;
/// What the model gets for a tool a dry run does not call
const DRY_RUN_RESULT: &str = "Not run: this is a dry run, and the tool may change something. Answer with what you have.";
/// A tool's answer is shortened to this many characters before the model reads it
const MAX_RESULT_CHARS: usize = 20_000;
/// Installed tools `tool_search` gives the agent, at most: the best matches of the chat's own tool
/// search, so a large install does not fill the model's context with schemas
const MAX_FOUND_TOOLS: usize = 3;

/// A function name the model can call: OpenAI names allow letters, digits, `_` and `-`
fn function_name(tool: &str, taken: &[String]) -> String {
    let mut name: String = tool.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    name.truncate(60);
    let base = name.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

fn shorten(text: String) -> String {
    if text.chars().count() <= MAX_RESULT_CHARS {
        return text;
    }
    let kept: String = text.chars().take(MAX_RESULT_CHARS).collect();
    format!("{kept}\n…(shortened: the result was longer than {MAX_RESULT_CHARS} characters)")
}

/// The tools a model step may call, as the model sees them
#[derive(Default)]
pub(super) struct Toolbox {
    /// (function name, tool name, its parts)
    tools: Vec<(String, String, ToolName)>,
    schemas: Vec<Value>,
}

impl Toolbox {
    pub(super) fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub(super) fn names(&self) -> Vec<String> {
        self.tools.iter().map(|(_, name, _)| name.clone()).collect()
    }

    fn has(&self, name: &str) -> bool {
        self.tools.iter().any(|(_, n, _)| n == name)
    }

    fn add(&mut self, name: String, parts: ToolName, info: NodeInfo) {
        let taken: Vec<String> = self.tools.iter().map(|(f, _, _)| f.clone()).collect();
        let function = function_name(&name, &taken);
        let parameters = info.input_schema.unwrap_or_else(|| json!({ "type": "object" }));
        let description = info.description.unwrap_or_else(|| format!("The tool {name}"));
        self.schemas.push(json!({ "type": "function", "function": { "name": function, "description": description, "parameters": parameters } }));
        self.tools.push((function, name, parts));
    }
}

/// The rounds of tool calls of one model step, and what they cost
#[derive(Default)]
pub(super) struct Rounds {
    /// The answer without tool calls, when the model gave one within the rounds
    pub last: Option<AskAnswer>,
    pub rounds: Vec<Value>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub model: String,
}

/// The step's own user message: its text, and the files sent with it
fn user_message(text: String, attachments: &[Value]) -> Value {
    let mut message = json!({ "role": "user", "content": text });
    if !attachments.is_empty() {
        message["attachments"] = Value::Array(attachments.to_vec());
    }
    message
}

impl Runner {
    /// The outside-content rule for this step, with what is installed now
    pub(super) fn untrusted(&self, st: &RunState, map: &Map<String, Value>) -> bool {
        let infos: Vec<Option<NodeInfo>> = map.get("tools").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|t| self.host.catalog().tool(t)).collect();
        !infos.is_empty() && untrusted_with_tools(st.run.outside_content, &infos)
    }

    pub(super) fn toolbox(&self, st: &mut RunState, map: &Map<String, Value>) -> Result<Toolbox, Stop> {
        let mut toolbox = Toolbox::default();
        for tool in map.get("tools").and_then(Value::as_array).into_iter().flatten() {
            let name = refs::to_text(&st.ctx.resolve(tool).map_err(Stop::Fail)?);
            let parts = tool_allowed(&st.info.permissions, &name).map_err(Stop::Fail)?;
            let info = self.host.catalog().tool(&name).unwrap_or_default();
            toolbox.add(name, parts, info);
        }
        Ok(toolbox)
    }

    /// `tool_search`: the installed tools the chat's own tool search (`tools.discover`) finds for
    /// the instruction, the best [`MAX_FOUND_TOOLS`] of them, as far as `permissions.tools` allows
    /// them. A tool that reaches the network is left out when that would let a step with outside
    /// content send data out without the owner's approval (`untrusted_with_tools`).
    async fn find_tools(&self, st: &mut RunState, map: &Map<String, Value>, query: &str, toolbox: &mut Toolbox) -> Result<Value, Stop> {
        let info = st.info.clone();
        let found = cancellable(st, self.host.call(&info, "tools.discover", json!({ "query": query }))).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)?;
        let allow_untrusted = map.get("allow_untrusted") == Some(&Value::Bool(true));
        let names = self.host.catalog().names();
        let (mut added, mut left_out) = (Vec::new(), Vec::new());
        for candidate in found.get("candidates").and_then(Value::as_array).into_iter().flatten().take(MAX_FOUND_TOOLS) {
            let (Some(kind), Some(id)) = (candidate.get("category").and_then(Value::as_str), candidate.get("id").and_then(Value::as_str)) else { continue };
            let prefix = format!("{kind}:{id}/");
            let functions = names.iter().filter(|n| n.starts_with(&prefix) || (kind == "skill" && **n == format!("skill:{id}")));
            for name in functions {
                if toolbox.has(name) {
                    continue;
                }
                let Ok(parts) = tool_allowed(&st.info.permissions, name) else {
                    left_out.push(json!({ "tool": name, "why": "not in permissions.tools" }));
                    continue;
                };
                let info = self.host.catalog().tool(name).unwrap_or_default();
                let mut with: Vec<Option<NodeInfo>> = toolbox.names().iter().map(|n| self.host.catalog().tool(n)).collect();
                with.push(Some(info.clone()));
                if !allow_untrusted && untrusted_with_tools(st.run.outside_content, &with) {
                    left_out.push(json!({ "tool": name, "why": "untrusted_with_tools" }));
                    continue;
                }
                toolbox.add(name.clone(), parts, info);
                added.push(name.clone());
            }
        }
        Ok(json!({ "found": added, "left_out": left_out }))
    }

    /// The paths and data URIs of `attachments`; a file reference becomes the file's full path.
    /// The host reads a path only where the automation may read (`permissions.folders`, the run's files).
    pub(super) fn attachments(&self, st: &mut RunState, map: &Map<String, Value>) -> Result<Vec<Value>, Stop> {
        let mut out = Vec::new();
        for item in map.get("attachments").and_then(Value::as_array).into_iter().flatten() {
            let value = st.ctx.resolve(item).map_err(Stop::Fail)?;
            let items = match value {
                Value::Array(items) => items,
                Value::Null => Vec::new(),
                one => vec![one],
            };
            for value in items {
                let source = if refs::is_file_ref(&value) {
                    st.ctx.file_path(&value).map(|p| p.display().to_string())
                } else {
                    value.as_str().map(String::from)
                };
                match source.filter(|s| !s.trim().is_empty()) {
                    Some(source) => out.push(Value::String(source)),
                    None => return Err(Stop::Fail(AutomationError::new(Kind::InvalidInput, format!("an attachment is a path, a data URI or a file reference, not {value}")))),
                }
            }
        }
        Ok(out)
    }

    /// The conversation a model step starts with, the chat it is kept in, and that chat for the
    /// record. Without `session` (or in a dry run) it is the step's system text and its user message. With
    /// `session`, the chat's messages come first: a chat without messages starts with the step's
    /// system text; in a chat that already has some, the step's `system` (when written) leads its
    /// user message, so the chat's earlier messages stay as they are.
    pub(super) async fn conversation(&self, st: &mut RunState, map: &Map<String, Value>, system: String, extra: Option<&str>, user: String) -> Result<(Vec<Value>, Option<String>, Value), Stop> {
        let attachments = self.attachments(st, map)?;
        let name = match map.get("session") {
            Some(value) => refs::to_text(&st.ctx.resolve(value).map_err(Stop::Fail)?).trim().to_string(),
            None => String::new(),
        };
        // A dry run changes nothing, a chat included: the step answers as if it named none
        if name.is_empty() || st.run.dry_run {
            let detail = if name.is_empty() { Value::Null } else { json!({ "session": name, "dry_run": "not kept: a dry run changes no chat" }) };
            let mut messages = vec![json!({ "role": "system", "content": system }), user_message(user, &attachments)];
            self.read_attachments(st, &mut messages).await?;
            return Ok((messages, None, detail));
        }
        if !permissions::allows_scope(&st.info.permissions, "write") {
            return Err(Stop::Fail(AutomationError::new(Kind::Permission, "`session` adds to a chat: it needs the scope `write` in the automation's permissions.scopes")));
        }
        let info = st.info.clone();
        let chat = cancellable(st, self.host.open_chat(&info, &name)).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)?;
        let detail = json!({ "session": chat.id, "new": chat.new });
        let mut messages = chat.history;
        if messages.is_empty() {
            messages.push(json!({ "role": "system", "content": system }));
            messages.push(user_message(user, &attachments));
        } else {
            let text = match extra {
                Some(extra) => format!("{extra}\n\n{user}"),
                None => user,
            };
            messages.push(user_message(text, &attachments));
        }
        self.read_attachments(st, &mut messages).await?;
        Ok((messages, Some(chat.id), detail))
    }

    /// The step's message (the last one) with its attachments read once, as content parts, when
    /// the host reads them; every round then sends the same parts
    async fn read_attachments(&self, st: &mut RunState, messages: &mut [Value]) -> Result<(), Stop> {
        let Some(message) = messages.last_mut() else { return Ok(()) };
        let sources: Vec<String> = message["attachments"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        if sources.is_empty() {
            return Ok(());
        }
        let (info, text) = (st.info.clone(), refs::to_text(&message["content"]));
        if let Some(parts) = cancellable(st, self.host.attachment_parts(&info, &sources, &text)).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)? {
            message["content"] = parts;
            if let Some(fields) = message.as_object_mut() {
                fields.remove("attachments");
            }
        }
        Ok(())
    }

    /// The end of a model step in a chat: when it asked more than once, the host logs its tool
    /// steps and final answer in place of the first answer, or takes back an empty first answer
    /// when it failed. A chat that could not be written is said in `detail.chat.kept`
    pub(super) async fn end_turn(&self, st: &mut RunState, session: Option<String>, turn_start: usize, messages: &[Value], outcome: Result<(KindOut, String), Stop>) -> Result<KindOut, Stop> {
        let Some(session) = session else { return outcome.map(|(out, _)| out) };
        let asked_again = messages.len() > turn_start;
        let (answer, model) = match &outcome {
            Ok((out, text)) => (Some(text.clone()), out.model.clone().unwrap_or_default()),
            Err(_) => (None, String::new()),
        };
        if !asked_again && answer.is_some() {
            return outcome.map(|(out, _)| out);
        }
        let end = ChatEnd { session, position: turn_start, rounds: messages.get(turn_start..).unwrap_or_default().to_vec(), answer, model };
        let info = st.info.clone();
        let kept = self.host.end_chat(&info, end).await;
        match outcome {
            Ok((mut out, _)) => {
                if let Err(error) = kept {
                    out.detail["chat"]["kept"] = json!(format!("the chat could not be written: {}", error.message));
                }
                Ok(out)
            }
            Err(stop) => Err(stop),
        }
    }

    /// Rounds of tool calls, up to `max_turns`: each call is run as the automation and its result
    /// given back to the model. Ends early when the model answers without calling a tool, or when
    /// `stop_when` holds.
    pub(super) async fn rounds(&self, st: &mut RunState, map: &Map<String, Value>, base: &AskRequest, messages: &mut Vec<Value>, toolbox: &Toolbox, max_turns: u64) -> Result<Rounds, Stop> {
        let mut out = Rounds::default();
        for turn in 0..max_turns {
            let request = AskRequest { messages: messages.clone(), tools: toolbox.schemas.clone(), ..base.clone() };
            let info = st.info.clone();
            let answer = cancellable(st, self.host.ask(&info, request)).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)?;
            out.prompt_tokens += answer.prompt_tokens;
            out.completion_tokens += answer.completion_tokens;
            out.model = answer.model.clone();
            if answer.tool_calls.is_empty() {
                out.last = Some(answer);
                break;
            }
            messages.push(json!({ "role": "assistant", "content": answer.text, "tool_calls": answer.tool_calls }));
            let mut calls = Vec::new();
            for call in &answer.tool_calls {
                let function = call["function"]["name"].as_str().unwrap_or_default();
                let arguments = call["function"]["arguments"].as_str().map(|a| serde_json::from_str(a).unwrap_or(Value::Null)).unwrap_or_else(|| call["function"]["arguments"].clone());
                let started = Instant::now();
                let mut skipped = false;
                let (tool, result) = match toolbox.tools.iter().find(|(f, _, _)| f == function) {
                    None => (function.to_string(), Err(AutomationError::new(Kind::NotFound, format!("there is no tool {function}; use one of the tools given")))),
                    // A dry run calls only tools that change nothing, as a `tool` step does
                    Some((_, name, _)) if st.run.dry_run && !self.host.catalog().tool(name).is_some_and(|info| info.read_only) => {
                        skipped = true;
                        (name.clone(), Ok(Value::String(DRY_RUN_RESULT.into())))
                    }
                    Some((_, name, parts)) => {
                        let input = if arguments.is_object() { arguments.clone() } else { json!({}) };
                        let info = st.info.clone();
                        let params = tools_call_params(parts, input);
                        st.mark_http(&params);
                        let raw = cancellable(st, self.host.call(&info, "tools.call", params)).await.ok_or(Stop::Cancelled)?;
                        (name.clone(), raw.and_then(|raw| tool_output(&parts.kind, raw)))
                    }
                };
                // A failed call goes back to the model as a result; it may try another way
                let content = match &result {
                    Ok(value) => shorten(refs::to_text(value)),
                    Err(error) => format!("error ({}): {}", error.kind, error.message),
                };
                messages.push(json!({ "role": "tool", "tool_call_id": call["id"], "content": content }));
                let mut record = json!({ "tool": tool, "input": arguments, "ok": result.is_ok(), "error": result.as_ref().err(), "ms": started.elapsed().as_millis() as u64 });
                if skipped {
                    record["dry_run"] = json!("not run: it may change something");
                }
                calls.push(record);
            }
            let round = json!({ "index": turn, "calls": calls });
            out.rounds.push(round.clone());
            if let Some(stop_when) = map.get("stop_when") {
                st.ctx.push_local("round", round);
                let stop = st.ctx.decide(stop_when);
                st.ctx.pop_locals(1);
                if stop.map_err(Stop::Fail)? {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// The answer after the rounds: the one the model gave, or (at `max_turns` or `stop_when`)
    /// one more turn without tools that asks for it
    pub(super) async fn final_answer(&self, st: &mut RunState, base: &AskRequest, messages: &mut Vec<Value>, rounds: &mut Rounds) -> Result<AskAnswer, Stop> {
        if let Some(answer) = rounds.last.take() {
            return Ok(answer);
        }
        messages.push(json!({ "role": "user", "content": "Give your final answer now, without calling tools." }));
        let request = AskRequest { messages: messages.clone(), ..base.clone() };
        let info = st.info.clone();
        let answer = cancellable(st, self.host.ask(&info, request)).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)?;
        rounds.prompt_tokens += answer.prompt_tokens;
        rounds.completion_tokens += answer.completion_tokens;
        if answer.text.trim().is_empty() {
            return Err(Stop::Fail(AutomationError::new(Kind::Limit, "max_turns reached and the model gave no answer when asked").with_details(json!({ "rounds": rounds.rounds }))));
        }
        Ok(answer)
    }

    pub(super) async fn agent(&self, st: &mut RunState, map: &Map<String, Value>) -> Result<KindOut, Stop> {
        let text = |st: &mut RunState, field: &str| -> Result<Option<String>, Stop> { map.get(field).map(|v| st.ctx.resolve(v).map(|v| refs::to_text(&v))).transpose().map_err(Stop::Fail) };
        let instruction = text(st, "agent")?.unwrap_or_default();
        let model = text(st, "model")?;
        if !permissions::allows_model(&st.info.permissions, model.as_deref()) {
            return Err(Stop::Fail(AutomationError::new(Kind::Permission, format!("the model `{}` is not in the automation's permissions.models", model.as_deref().unwrap_or("default (needs *)")))));
        }
        let data = match map.get("with") {
            Some(with) => st.ctx.resolve(with).map_err(Stop::Fail)?,
            None => Value::Null,
        };
        let mut toolbox = self.toolbox(st, map)?;
        let found = match map.get("tool_search") == Some(&Value::Bool(true)) {
            true => self.find_tools(st, map, &instruction, &mut toolbox).await?,
            false => Value::Null,
        };
        let extra = text(st, "system")?;
        let system = match &extra {
            Some(extra) => format!("{STEP_INSTRUCTIONS} Use the tools when they help; answer when you have what you need.\n\n{extra}"),
            None => format!("{STEP_INSTRUCTIONS} Use the tools when they help; answer when you have what you need."),
        };
        let mut user = instruction.clone();
        match &data {
            Value::Null => {}
            Value::String(text) => user.push_str(&format!("\n\nData:\n{text}")),
            other => user.push_str(&format!("\n\nData:\n{other}")),
        }
        let (mut messages, session, chat) = self.conversation(st, map, system, extra.as_deref(), user).await?;
        let turn_start = messages.len();
        let output_schema = map.get("output_schema").cloned();
        let max_turns = map.get("max_turns").and_then(Value::as_u64).unwrap_or(DEFAULT_TURNS).clamp(1, MAX_TURNS);
        let base = AskRequest {
            model: model.clone(),
            think: map.get("think").and_then(Value::as_str).map(String::from),
            max_tokens: map.get("max_tokens").and_then(Value::as_u64),
            session: session.clone(),
            turn_start,
            ..Default::default()
        };
        let outcome = async {
            let mut rounds = self.rounds(st, map, &base, &mut messages, &toolbox, max_turns).await?;
            let with_schema = AskRequest { output_schema: output_schema.clone(), ..base.clone() };
            let answer = self.final_answer(st, &with_schema, &mut messages, &mut rounds).await?;
            let mut text = answer.text.clone();
            let result = match &output_schema {
                None => Value::String(answer.text.trim().to_string()),
                Some(schema) => match check_answer(&answer.text, schema) {
                    Ok(value) => value,
                    Err(_) => {
                        // Once more, with the answer's shape fixed by the schema
                        messages.push(json!({ "role": "assistant", "content": answer.text }));
                        messages.push(json!({ "role": "user", "content": "Answer again with JSON only, in the required shape." }));
                        let request = AskRequest { messages: messages.clone(), ..with_schema.clone() };
                        let info = st.info.clone();
                        let again = cancellable(st, self.host.ask(&info, request)).await.ok_or(Stop::Cancelled)?.map_err(Stop::Fail)?;
                        rounds.prompt_tokens += again.prompt_tokens;
                        rounds.completion_tokens += again.completion_tokens;
                        text = again.text.clone();
                        check_answer(&again.text, schema).map_err(|problems| Stop::Fail(AutomationError::new(Kind::InvalidOutput, format!("the answer did not match output_schema: {}", problems.join("; "))).with_details(json!({ "answer": again.text }))))?
                    }
                },
            };
            let used_model = if rounds.model.is_empty() { answer.model.clone() } else { rounds.model.clone() };
            let mut out = KindOut::new(result, json!({ "agent": instruction, "with": data, "model": model, "tools": toolbox.names() }));
            out.tokens = json!({ "prompt": rounds.prompt_tokens, "completion": rounds.completion_tokens });
            out.model = Some(used_model);
            out.detail = json!({ "rounds": rounds.rounds, "thinking": answer.thinking });
            if !chat.is_null() {
                out.detail["chat"] = chat;
            }
            if !found.is_null() {
                out.detail["tool_search"] = found;
            }
            out.extra.insert("rounds".into(), json!(rounds.rounds.len()));
            Ok::<(KindOut, String), Stop>((out, text))
        }
        .await;
        self.end_turn(st, session, turn_start, &messages, outcome).await
    }
}
