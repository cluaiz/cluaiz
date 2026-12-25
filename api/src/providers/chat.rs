//! A provider's model as the model of the Engine's own chat (`/v1/chat/completions` with memory,
//! the chat's ledger, Engine tools, context planning and stream controls). The Engine renders the
//! conversation as for an installed model; `ProviderRun` sends it to the provider and streams the
//! answer back as tokens in the Engine's form: thinking between `<think>` tags, calls as
//! `<tool_call>` blocks. `open` is shared with the terminal (`cmd/src/chat/provider.rs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cluaiz_core::providers::Target;
use serde_json::{json, Value};

use super::compat::Compat;
use super::errors::{
    classify, error_message, refused_calls, refused_field, send_error, thinking_required,
    tool_call_refused, Failure,
};
use super::history::{drop_oldest_turn, openai_conversation, openai_conversation_with_parts};
use super::request::{chat_body, drop_thinking_off, ChatParts, Sampling, Thinking, OPTIONAL_FIELDS};
use super::stream::{data_of, sse_lines, Decoder, Read, THINK_END, THINK_START};
use super::{http, retry};

/// Most turns taken out of one request before the context error is returned as it is
const MOST_DROPS: usize = 16;

/// Sent once when a provider refused a call to a function it was not given
const TOOLS_REMINDER: &str = "Call only the functions listed in tools. To use another installed tool, call load_tool with its id first; its functions are then listed.";

/// What sending a chat request gave
pub enum Opened {
    /// The provider streams its answer
    Stream {
        response: reqwest::Response,
        key: Option<String>,
    },
    /// The provider refused a call to a function it was not given and named the call: it goes
    /// on to the Engine as the answer (`<tool_call>` blocks), which answers it as for an
    /// installed model
    Calls(String),
}

/// How `open` may change a request that fails
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// Take out the oldest turns when the provider says the request does not fit
    pub drop_turns: bool,
}

/// What `open` changed in the request
#[derive(Debug, Default, Clone)]
pub struct Opening {
    /// Messages taken out to fit the context
    pub dropped: usize,
    /// Optional fields the provider refused, left out
    pub left_out: Vec<String>,
    /// The model refused thinking off (it always thinks); the request went without it
    pub thinks_always: bool,
}

/// Sends a chat request until it is answered or cannot be: a rate limit or a busy provider is
/// waited for, a connection that did not open is tried once more, a field the provider does not
/// take is left out, a request that does not fit loses its oldest turns (`room.drop_turns`), and a
/// refused call is passed on. Every wait ends when `cancel` is set.
pub async fn open(
    target: &Target,
    body: &mut Value,
    room: Room,
    cancel: Option<&AtomicBool>,
) -> Result<(Opened, Opening), String> {
    let mut opening = Opening::default();
    let mut turns_dropped = 0usize;
    let mut reminded = false;
    let mut retries = 0u32;
    let mut send_retries = 0u32;
    loop {
        let (builder, key) = http::chat_request(target).await?;
        let response = match http::send(builder.body(body.to_string()), &target.config).await {
            Ok(response) => response,
            Err(error) => {
                send_retries += 1;
                if let Some(wait) = retry::wait_after_send_error(&error, send_retries) {
                    tracing::warn!(
                        "🔁 [Provider] {} did not answer ({}); trying once more",
                        target.provider,
                        send_error(target, &error, key.as_deref())
                    );
                    if retry::pause(wait, cancel).await {
                        continue;
                    }
                }
                return Err(send_error(target, &error, key.as_deref()));
            }
        };
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok((Opened::Stream { response, key }, opening));
        }
        let header_wait = retry::retry_after(response.headers());
        let text = response.text().await.unwrap_or_default();
        let wait_hint = header_wait.or_else(|| retry::retry_after_text(&text));
        let message = error_message(target, status, &text, key.as_deref());
        let failure = classify(status, &text);

        // Checked before a full context: a refused call is never answered by dropping turns.
        // The model called a function that is not in `tools` (such as a suggested tool it did
        // not load), and the provider refused it: the call it names is passed on; without one,
        // the request is sent once more with a reminder of how tools are loaded.
        let refused = status == 400 && tool_call_refused(&text);
        if refused {
            if let Some(calls) = refused_calls(&text) {
                return Ok((Opened::Calls(calls), opening));
            }
            if !reminded {
                reminded = true;
                if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
                    messages.push(json!({ "role": "system", "content": TOOLS_REMINDER }));
                }
                continue;
            }
        }
        // Claude needs `max_tokens`; a model with a lower limit than the Engine's default gets
        // the request again with a smaller one. Tried before dropping turns: "input length and
        // `max_tokens` exceed context limit" often fits once the answer budget is smaller.
        let max_tokens = body["max_tokens"].as_u64().unwrap_or(0) as usize;
        if status == 400
            && text.contains("max_tokens")
            && max_tokens > super::anthropic::SMALL_MAX_TOKENS
            && Compat::wire_of(&target.config) == super::compat::Wire::Anthropic
        {
            body["max_tokens"] = json!(super::anthropic::SMALL_MAX_TOKENS);
            continue;
        }
        // A refused call is never a full context, also after its reminder was sent
        if failure == Failure::ContextFull && !refused && room.drop_turns && turns_dropped < MOST_DROPS {
            let removed = body
                .get_mut("messages")
                .and_then(Value::as_array_mut)
                .map(drop_oldest_turn)
                .unwrap_or(0);
            if removed > 0 {
                opening.dropped += removed;
                turns_dropped += 1;
                continue;
            }
        }
        // A model that cannot stop thinking refused a request that asked it to: sent again
        // without that ask; its thinking is shown as it comes
        if thinking_required(status, &text) && drop_thinking_off(body) {
            tracing::warn!("🧠 [Provider] {} thinks always ({}); asked again without thinking off", target.full_name(), message);
            opening.thinks_always = true;
            continue;
        }
        // A field the Engine added on its own that this provider does not take
        let sent: Vec<&str> = OPTIONAL_FIELDS
            .iter()
            .copied()
            .filter(|f| body.get(*f).is_some())
            .collect();
        if let Some(field) = refused_field(status, &text, &sent) {
            tracing::warn!("🧩 [Provider] {} does not take `{field}`; sent again without it (set `compat` in providers.json to say so ahead)", target.provider);
            if let Some(fields) = body.as_object_mut() {
                fields.remove(field);
            }
            opening.left_out.push(field.to_string());
            continue;
        }
        retries += 1;
        if let Some(wait) = retry::wait_after(failure, retries, wait_hint) {
            tracing::warn!(
                "🔁 [Provider] {message}; trying again in {:.1}s",
                wait.as_secs_f32()
            );
            if retry::pause(wait, cancel).await {
                continue;
            }
        }
        return Err(message);
    }
}

/// A provider's model as the chat's model
pub struct ProviderRun {
    pub target: Target,
    /// The request's own `max_tokens` (the Engine's default, the whole context, is not sent)
    pub max_tokens: Option<usize>,
    /// OpenAI fields the Engine's prompt does not carry (`stop`, `logit_bias`, `user`)
    pub extra: serde_json::Map<String, Value>,
    /// What the last generation used, in the form of a loaded model's report
    report: cluaiz_runtime::GenerationContext,
}

impl ProviderRun {
    pub fn new(
        target: Target,
        max_tokens: Option<usize>,
        extra: serde_json::Map<String, Value>,
    ) -> Self {
        Self {
            target,
            max_tokens,
            extra,
            report: Default::default(),
        }
    }

    pub async fn last_report(&self) -> Option<cluaiz_runtime::ContextReport> {
        self.report.lock().await.clone()
    }

    /// One generation of the turn: `prompt` is the Engine's prompt (a chat envelope as JSON)
    pub async fn dispatch(
        &self,
        prompt: &str,
        max_tokens: usize,
        think_mode: &str,
        effort: cluaiz_core::ThinkingBudget,
        cancel: Arc<AtomicBool>,
    ) -> cluaiz_runtime::HostResponse {
        use cluaiz_runtime::HostResponse;
        let envelope: Value = match serde_json::from_str(prompt) {
            Ok(envelope) => envelope,
            Err(error) => {
                return HostResponse::Error(format!(
                    "the prompt for {} is not a chat envelope: {error}",
                    self.target.full_name()
                ))
            }
        };
        let pairs: Vec<(String, String)> = envelope["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| {
                let content = match &m["content"] {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                (m["role"].as_str().unwrap_or("user").to_string(), content)
            })
            .collect();
        self.send(
            openai_conversation(&pairs, Some(&self.target)),
            &envelope,
            max_tokens,
            think_mode,
            effort,
            cancel,
        )
        .await
    }

    /// One generation of a turn with attachments: `prepared` holds the decoded images and sounds;
    /// `prompt` (the turn's text envelope) gives the tools and the samplers
    pub async fn dispatch_prepared(
        &self,
        prepared: cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>,
        prompt: &str,
        max_tokens: usize,
        think_mode: &str,
        effort: cluaiz_core::ThinkingBudget,
        cancel: Arc<AtomicBool>,
    ) -> cluaiz_runtime::HostResponse {
        let envelope: Value = serde_json::from_str(prompt).unwrap_or_else(|_| json!({}));
        match openai_conversation_with_parts(prepared.messages, Some(&self.target)) {
            Ok(messages) => {
                self.send(messages, &envelope, max_tokens, think_mode, effort, cancel)
                    .await
            }
            Err(error) => cluaiz_runtime::HostResponse::Error(error),
        }
    }

    fn step_body(
        &self,
        compat: &Compat,
        messages: Vec<Value>,
        envelope: &Value,
        max_tokens: usize,
        thinking: Thinking,
    ) -> Value {
        let limit = self.max_tokens.map(|requested| requested.min(max_tokens));
        let sampling = Sampling::from_request(&envelope["samplers"], limit);
        let parts = ChatParts {
            model: &self.target.model,
            messages,
            sampling: &sampling,
            thinking,
            tools: envelope.get("tools"),
            response_format: envelope.get("response_format"),
            extra: Some(&self.extra),
        };
        chat_body(compat, parts)
    }

    async fn send(
        &self,
        messages: Vec<Value>,
        envelope: &Value,
        max_tokens: usize,
        think_mode: &str,
        effort: cluaiz_core::ThinkingBudget,
        cancel: Arc<AtomicBool>,
    ) -> cluaiz_runtime::HostResponse {
        use cluaiz_runtime::HostResponse;
        let mut report = self.report.clone().lock_owned().await;
        *report = None;
        let target = self.target.clone();
        let compat = Compat::of(&target);
        let thinking = Thinking::of(think_mode, effort);
        let mut body = self.step_body(&compat, messages, envelope, max_tokens, thinking);
        let room = Room { drop_turns: true };
        // A provider may take seconds until it begins to answer: a stop does not wait for that
        let opened = tokio::select! {
            opened = open(&target, &mut body, room, Some(&cancel)) => opened,
            _ = retry::stopped(&cancel) => Err("The answer was stopped".to_string()),
        };
        let (response, key, opening) = match opened {
            Ok((Opened::Stream { response, key }, opening)) => (response, key, opening),
            Ok((Opened::Calls(calls), _)) => {
                let (tx, rx) = tokio::sync::mpsc::channel::<String>(1);
                let _ = tx.try_send(calls);
                return HostResponse::TokenStream(rx);
            }
            Err(message) => return HostResponse::Error(message),
        };

        let (tx, rx) = tokio::sync::mpsc::channel::<String>(512);
        let n_ctx = target.context() as usize;
        tokio::spawn(async move {
            let mut response = response;
            let mut key = key;
            let mut opening = opening;
            let mut empty_tries = 0u32;
            let mut in_think = false;
            let mut stop = "eos";
            let finished = loop {
                let mut decoder = Decoder::new(&compat);
                let mut pending: Vec<u8> = Vec::new();
                let mut tick = tokio::time::interval(Duration::from_millis(100));
                let mut failed: Option<String> = None;
                'read: loop {
                    let chunk = tokio::select! {
                        chunk = response.chunk() => chunk,
                        _ = tick.tick() => {
                            if cancel.load(Ordering::Relaxed) || tx.is_closed() {
                                stop = "cancel";
                                break;
                            }
                            continue;
                        }
                    };
                    let chunk = match chunk {
                        Ok(Some(chunk)) => chunk,
                        Ok(None) => break,
                        Err(error) => {
                            failed = Some(send_error(&target, &error, key.as_deref()));
                            break;
                        }
                    };
                    for line in sse_lines(&mut pending, &chunk) {
                        let Some(data) = data_of(&line) else { continue };
                        match decoder.read(data) {
                            Read::Done => break 'read,
                            Read::Nothing => {}
                            Read::Error { message, raw } => {
                                // A refused call to a function not in `tools` goes on to the
                                // Engine, which answers it as for an installed model
                                if let Some(calls) = tool_call_refused(&raw)
                                    .then(|| refused_calls(&raw))
                                    .flatten()
                                {
                                    let mut text = String::new();
                                    if in_think {
                                        text.push_str(THINK_END);
                                    }
                                    text.push('\n');
                                    text.push_str(&calls);
                                    let _ = tx.send(text).await;
                                    return;
                                }
                                failed = Some(format!(
                                    "{}: {}",
                                    target.provider,
                                    cluaiz_core::providers::redact(&message, key.as_deref())
                                ));
                                break 'read;
                            }
                            // Thinking is passed on as it comes, also with thinking off (a
                            // model may think anyway); whether it is shown is the caller's
                            Read::Piece { thinking, text, .. } => {
                                let mut out = String::new();
                                if let Some(thinking) = thinking {
                                    if !in_think {
                                        out.push_str(THINK_START);
                                        in_think = true;
                                    }
                                    out.push_str(&thinking);
                                }
                                if let Some(text) = text {
                                    if in_think {
                                        out.push_str(THINK_END);
                                        in_think = false;
                                    }
                                    out.push_str(&text);
                                }
                                if !out.is_empty() && tx.send(out).await.is_err() {
                                    stop = "cancel";
                                    break 'read;
                                }
                            }
                        }
                    }
                }
                // An answer that gave nothing at all (no text, thinking or call) is asked for once
                // more, as is a stream that broke before anything came
                if !decoder.produced()
                    && stop != "cancel"
                    && empty_tries < retry::EMPTY_ANSWER_TRIES
                {
                    empty_tries += 1;
                    tracing::warn!(
                        "🔁 [Provider] {} answered nothing{}; asking once more",
                        target.provider,
                        failed
                            .as_deref()
                            .map(|f| format!(" ({f})"))
                            .unwrap_or_default()
                    );
                    match open(&target, &mut body, room, Some(&cancel)).await {
                        Ok((
                            Opened::Stream {
                                response: again,
                                key: again_key,
                            },
                            again_opening,
                        )) => {
                            response = again;
                            key = again_key;
                            opening.dropped += again_opening.dropped;
                            continue;
                        }
                        Ok((Opened::Calls(calls), _)) => {
                            let _ = tx.send(calls).await;
                            return;
                        }
                        Err(message) => {
                            let _ = tx.send(format!("[ERROR: {message}]")).await;
                            return;
                        }
                    }
                }
                if let Some(message) = failed {
                    let _ = tx.send(format!("[ERROR: {message}]")).await;
                    return;
                }
                break decoder.finish(&target.provider);
            };
            let mut tail = finished.text;
            if in_think {
                tail.push_str(THINK_END);
            }
            for block in finished.calls {
                tail.push('\n');
                tail.push_str(&block);
            }
            if finished.finish.as_deref() == Some("length") {
                stop = "limit";
            }
            let (prompt_tokens, n_tokens) = finished.usage.unwrap_or((0, 0));
            let cached = finished.cached.unwrap_or(0).min(prompt_tokens);
            *report = Some(cluaiz_runtime::ContextReport {
                n_ctx,
                prompt_tokens,
                // Prompt tokens the provider read from its cache, as it counted them
                cache_n: cached,
                processed_tokens: prompt_tokens.saturating_sub(cached),
                n_tokens,
                dropped_messages: opening.dropped,
                truncated: stop == "limit" || opening.dropped > 0,
                stop,
                kv_reuse: "prefix",
                cause: "provider",
                ..Default::default()
            });
            drop(report);
            if !tail.is_empty() {
                let _ = tx.send(tail).await;
            }
        });
        HostResponse::TokenStream(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_continuation_sends_only_the_remaining_explicit_budget() {
        let target = Target {
            provider: "test".into(),
            model: "test-model".into(),
            config: cluaiz_core::providers::Provider::new("https://example.com/v1"),
        };
        let compat = Compat::of(&target);
        let body = |run: &ProviderRun, remaining| run.step_body(
            &compat, vec![], &json!({}), remaining, Thinking::of("off", Default::default()),
        );
        let run = ProviderRun::new(target.clone(), Some(100), Default::default());
        assert_eq!(body(&run, 60)["max_tokens"], 60);
        assert_eq!(body(&run, 110)["max_tokens"], 100);
        let unlimited = ProviderRun::new(target, None, Default::default());
        assert!(body(&unlimited, 60).get("max_tokens").is_none());
    }

    /// Answers every request on a local port with one 400 body and counts the requests
    fn refusing_server(body: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        answering_server(vec![(400, body)]).0
    }

    /// Answers request n with `answers[n]` (the last one again after the list) and keeps the
    /// request bodies
    #[allow(clippy::type_complexity)]
    fn answering_server(answers: Vec<(u16, &'static str)>) -> ((String, std::sync::Arc<std::sync::atomic::AtomicUsize>), std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = bodies.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                // Read the head, then the body its Content-Length names
                loop {
                    let read = stream.read(&mut buffer).unwrap_or(0);
                    if read == 0 { break; }
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request);
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end].lines()
                            .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length { break; }
                    }
                }
                let index = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let text = String::from_utf8_lossy(&request).into_owned();
                kept.lock().unwrap().push(text.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default());
                let (status, body) = answers[index.min(answers.len() - 1)];
                let answer = format!("HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        ((url, seen), bodies)
    }

    #[tokio::test]
    async fn a_refused_call_is_passed_on_before_any_turn_is_dropped() {
        // The tool's name says "context", so the words alone read as a full context: the refused
        // call is still passed on, and no turn is dropped
        for body in [
            r#"{"error":{"message":"tool call validation failed: attempted to call tool 'read_context' which was not in request.tools","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"{\"name\": \"read_context\", \"arguments\": {\"path\": \"src/context.rs\"}}"}}"#,
            r#"{"error":{"message":"tool call validation failed: attempted to call tool 'read_file' which was not in request.tools","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"{\"name\": \"read_file\", \"arguments\": {\"path\": \"src/context.rs\", \"note\": \"the context is too long\"}}"}}"#,
        ] {
            let (url, seen) = refusing_server(body);
            let mut config = cluaiz_core::providers::Provider::new(&url);
            config.auth = Some("none".into());
            let target = Target { provider: "test".into(), model: "test-model".into(), config };
            let mut request = json!({"model": "test-model", "messages": [
                {"role": "system", "content": "rules"},
                {"role": "user", "content": "first"},
                {"role": "assistant", "content": "one"},
                {"role": "user", "content": "second"},
                {"role": "assistant", "content": "two"},
                {"role": "user", "content": "third"}
            ]});
            let (opened, opening) = open(&target, &mut request, Room { drop_turns: true }, None).await.unwrap();
            assert!(matches!(opened, Opened::Calls(_)));
            assert_eq!(opening.dropped, 0);
            assert_eq!(request["messages"].as_array().unwrap().len(), 6);
            assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn a_refused_call_without_a_readable_call_never_drops_turns() {
        // Words that read as a full context, a refusal with no call to pass on: the reminder is
        // sent once, then the error goes back; no turn is dropped either time
        let body = r#"{"error":{"message":"tool call validation failed: the prompt is too long for tool 'read_context' tokens","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"I will read it"}}"#;
        let (url, seen) = refusing_server(body);
        let mut config = cluaiz_core::providers::Provider::new(&url);
        config.auth = Some("none".into());
        let target = Target { provider: "test".into(), model: "test-model".into(), config };
        let mut request = json!({"model": "test-model", "messages": [
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "one"},
            {"role": "user", "content": "second"}
        ]});
        assert!(open(&target, &mut request, Room { drop_turns: true }, None).await.is_err());
        let messages = request["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 4, "the three turns and the reminder: {messages:?}");
        assert_eq!(messages[0]["content"], "first");
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_refusal_under_a_generic_code_never_drops_turns() {
        // Only generic codes, so the words alone make it a full context: only the refusal guard
        // keeps the turns
        let body = r#"{"error":{"message":"tool call validation failed: the prompt is too long for tool 'read_context' tokens","type":"invalid_request_error","failed_generation":"I will read it"}}"#;
        assert_eq!(super::super::errors::classify(400, body), Failure::ContextFull);
        let (url, seen) = refusing_server(body);
        let mut config = cluaiz_core::providers::Provider::new(&url);
        config.auth = Some("none".into());
        let target = Target { provider: "test".into(), model: "test-model".into(), config };
        let mut request = json!({"model": "test-model", "messages": [
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "one"},
            {"role": "user", "content": "second"}
        ]});
        assert!(open(&target, &mut request, Room { drop_turns: true }, None).await.is_err());
        let messages = request["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 4, "the three turns and the reminder: {messages:?}");
        assert_eq!(messages[0]["content"], "first");
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_smaller_answer_budget_is_tried_before_any_turn_is_dropped() {
        let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"input length and `max_tokens` exceed context limit: 175000 + 32000 > 200000, decrease input length or `max_tokens` and try again"}}"#;
        assert_eq!(super::super::errors::classify(400, body), Failure::ContextFull);
        let ((url, seen), bodies) = answering_server(vec![(400, body), (200, "")]);
        let mut config = cluaiz_core::providers::Provider::new(&url);
        config.auth = Some("none".into());
        config.kind = cluaiz_core::providers::ANTHROPIC.into();
        let target = Target { provider: "claude".into(), model: "claude-test".into(), config };
        let mut request = json!({"model": "claude-test", "max_tokens": 32000, "messages": [
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "one"},
            {"role": "user", "content": "second"}
        ]});
        let (opened, opening) = open(&target, &mut request, Room { drop_turns: true }, None).await.unwrap();
        assert!(matches!(opened, Opened::Stream { .. }));
        assert_eq!(opening.dropped, 0);
        assert_eq!(request["messages"].as_array().unwrap().len(), 3);
        assert_eq!(request["max_tokens"], super::super::anthropic::SMALL_MAX_TOKENS);
        assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), 2, "one retry");
        let sent: Value = serde_json::from_str(&bodies.lock().unwrap()[1]).unwrap();
        assert_eq!(sent["max_tokens"], super::super::anthropic::SMALL_MAX_TOKENS);
    }
}
