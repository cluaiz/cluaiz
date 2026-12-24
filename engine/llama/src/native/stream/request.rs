//! What a generation request asks for: the prompt text, or the API's JSON envelope with the messages and
//! the request's own settings (samplers, thinking, output shape, tools, stops). Parsed once, before
//! anything touches the model.

use cluaiz_core::chat::Turn;

/// A request's tools: their schemas, whether calls are read from the answer, and `tool_choice`
pub(super) type Tools = (serde_json::Value, bool, Option<String>);

/// The parsed request
#[derive(Default)]
pub(super) struct Request {
    /// A continuation (`[PIVOT_CONTINUE]`): appended to what the context already holds
    pub is_pivot: bool,
    /// The prompt without the continuation marker
    pub text: String,
    /// The envelope's messages (or its `pivot_prompt` as one user message); empty for plain text
    pub messages: Vec<(String, String)>,
    pub samplers: Option<serde_json::Value>,
    pub think_mode: Option<String>,
    pub reasoning_effort: Option<cluaiz_core::ThinkingBudget>,
    /// The answer's shape: `grammar` (GBNF) or `response_format` (JSON / JSON schema)
    pub output: Option<cluaiz_core::OutputConstraint>,
    pub budget_message: Option<String>,
    pub kv_reuse: Option<String>,
    /// Function schemas the model's own template renders (native tool calls), whether calls are read
    /// from the answer (`parse_tools: false` keeps the same prompt for a job that wants plain text,
    /// like an idle-time card), and the request's `tool_choice` ("none", "required"; missing = "auto")
    pub tools: Option<Tools>,
    /// OpenAI `parallel_tool_calls`: the template and grammar allow several calls in one answer
    pub parallel_tool_calls: bool,
    /// Thinking off without changing the start of the prompt (a job that reuses a chat's KV)
    pub keep_prefix: bool,
    /// Debug: the rendered prompt goes into the context report (template tests)
    pub return_prompt: bool,
    /// Whose turn it is: in shared steps a spoken one is read first and a job last
    pub turn: Turn,
    /// OpenAI `stop`: the answer ends before the first of these strings (not sent)
    pub stops: Vec<String>,
    /// OpenAI `logit_bias` as [token, bias] pairs (`ChatEnvelope::logit_bias`)
    pub logit_bias: Vec<(i32, f32)>,
}

impl Request {
    pub fn parse(prompt: &str) -> Self {
        let is_pivot = prompt.starts_with("[PIVOT_CONTINUE]");
        let text = if is_pivot { prompt.trim_start_matches("[PIVOT_CONTINUE]").trim_start().to_string() } else { prompt.to_string() };
        let mut request = Request { is_pivot, text, ..Default::default() };
        let Ok(envelope) = serde_json::from_str::<serde_json::Value>(&request.text) else { return request };
        if !envelope.is_object() || (envelope.get("messages").is_none() && envelope.get("pivot_prompt").is_none()) {
            return request;
        }
        if let Some(pivot) = envelope.get("pivot_prompt").and_then(|p| p.as_str()) {
            request.messages.push(("user".to_string(), pivot.to_string()));
        } else if let Some(msgs) = envelope.get("messages").and_then(|m| m.as_array()) {
            for m in msgs {
                let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("user").to_string();
                let content = m.get("content").and_then(|c| c.as_str()).unwrap_or("").to_string();
                request.messages.push((role, content));
            }
        }
        request.samplers = envelope.get("samplers").cloned();
        request.think_mode = envelope.get("think_mode").and_then(|t| t.as_str()).map(|s| s.to_string());
        request.reasoning_effort =
            envelope.get("reasoning_effort").cloned().and_then(|e| serde_json::from_value::<cluaiz_core::ThinkingBudget>(e).ok());
        request.output = cluaiz_core::OutputConstraint::from_request(envelope.get("grammar").and_then(|g| g.as_str()), envelope.get("response_format"));
        request.budget_message =
            envelope.get("reasoning_budget_message").and_then(|m| m.as_str()).filter(|m| !m.is_empty()).map(|m| m.to_string());
        request.kv_reuse = envelope.get("kv_reuse").and_then(|m| m.as_str()).map(|m| m.to_string());
        request.tools = envelope.get("tools").filter(|t| t.as_array().is_some_and(|a| !a.is_empty())).cloned().map(|tools| {
            (
                tools,
                envelope.get("parse_tools").and_then(|p| p.as_bool()) != Some(false),
                envelope.get("tool_choice").and_then(|c| c.as_str()).map(str::to_string),
            )
        });
        request.parallel_tool_calls = envelope.get("parallel_tool_calls").and_then(|p| p.as_bool()) == Some(true);
        request.keep_prefix = envelope.get("thinking_off_keeps_prefix").and_then(|k| k.as_bool()) == Some(true);
        request.return_prompt = envelope.get("return_prompt").and_then(|k| k.as_bool()) == Some(true);
        request.turn = if envelope.get("background").and_then(|k| k.as_bool()) == Some(true) {
            Turn::Job
        } else {
            envelope.get("turn").and_then(|t| serde_json::from_value(t.clone()).ok()).unwrap_or_default()
        };
        request.stops = envelope
            .get("stop")
            .and_then(|s| s.as_array())
            .map(|s| s.iter().filter_map(|v| v.as_str()).filter(|v| !v.is_empty()).map(str::to_string).collect())
            .unwrap_or_default();
        request.logit_bias = envelope.get("logit_bias").and_then(|b| serde_json::from_value(b.clone()).ok()).unwrap_or_default();
        request
    }

    /// The think mode, lowercase ("auto" when the request named none)
    pub fn think_mode(&self) -> String {
        self.think_mode.as_deref().unwrap_or("auto").to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, Turn};

    #[test]
    fn plain_text_envelopes_and_continuations_are_read() {
        let plain = Request::parse("hello");
        assert!(!plain.is_pivot && plain.messages.is_empty() && plain.text == "hello" && plain.think_mode() == "auto");
        let pivot = Request::parse("[PIVOT_CONTINUE]  more");
        assert!(pivot.is_pivot && pivot.text == "more");
        let env = Request::parse(
            r#"{"messages":[{"role":"system","content":"s"},{"content":"u"}],"think_mode":"OFF","stop":["x",""],"logit_bias":[[5,-1.5]],
                "tools":[{"type":"function"}],"parse_tools":false,"tool_choice":"none","parallel_tool_calls":true,"background":true,"kv_reuse":"chunk","reasoning_budget_message":""}"#,
        );
        assert_eq!(env.messages, vec![("system".into(), "s".into()), ("user".into(), "u".into())]);
        assert_eq!((env.think_mode(), env.stops.clone(), env.logit_bias.clone()), ("off".into(), vec!["x".to_string()], vec![(5, -1.5)]));
        let (_, parse, choice) = env.tools.clone().unwrap();
        assert!(!parse && choice.as_deref() == Some("none") && env.parallel_tool_calls && env.turn == Turn::Job && env.kv_reuse.as_deref() == Some("chunk") && env.budget_message.is_none());
        for turn in [Turn::Spoken, Turn::Chat, Turn::Job] {
            assert_eq!(Request::parse(&turn.mark(r#"{"messages":[]}"#.into())).turn, turn);
        }
        assert_eq!(Request::parse(r#"{"messages":[],"turn":"x"}"#).turn, Turn::Chat);
        // An object without messages is a plain prompt
        assert!(Request::parse(r#"{"a":1}"#).messages.is_empty());
        assert_eq!(Request::parse(r#"{"pivot_prompt":"go on"}"#).messages, vec![("user".into(), "go on".into())]);
    }
}
