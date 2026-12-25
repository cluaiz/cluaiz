//! Chat request envelope for legacy text and typed message content, and the context rules the
//! engine applies with the model's real token counts.

use crate::settings::{ContextShiftingMode, SamplerDefaults, ThinkingBudget};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage<Content = String> {
    pub role: String,
    pub content: Content,
}

impl ChatMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

/// Whose turn a request is, in the order in which the slots of one model read prompts. The Engine sets it;
/// a client cannot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    /// An answer in a call: somebody waits for it in silence
    Spoken,
    #[default]
    Chat,
    /// A background job or idle-time work (card, summary): nobody waits for its first word
    Job,
}

impl Turn {
    /// `prompt` (`ChatEnvelope::to_prompt`) with its turn. At the end, because a slot finds the chat it
    /// has read before by the start of this text
    pub fn mark(self, prompt: String) -> String {
        match (self, prompt.strip_suffix('}')) {
            (Self::Chat, _) | (_, None) => prompt,
            (turn, Some(start)) => format!("{start},\"turn\":{}}}", serde_json::json!(turn)),
        }
    }
}

/// Shared generation options and messages. The default text form uses `to_prompt`;
/// prepared media stays typed inside the process for its backend consumer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatEnvelope<Content = String> {
    pub messages: Vec<ChatMessage<Content>>,
    /// Values sent with this request; null = the user's setting, then the model's default, then llama.cpp's
    pub samplers: SamplerDefaults,
    /// "on", "off" or "auto" (`FeatureState::name`)
    pub think_mode: String,
    pub reasoning_effort: ThinkingBudget,
    pub reasoning_budget_message: Option<String>,
    pub chat_template_kwargs: Option<serde_json::Value>,
    pub grammar: Option<String>,
    pub response_format: Option<serde_json::Value>,
    /// Native tool schemas survive text/media conversion; omitted for callers without tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<serde_json::Value>,
    /// OpenAI `tool_choice` as llama.cpp takes it: "none" or "required" (a named function arrives
    /// as "required" with `tools` cut to that function); None = "auto". Kept through text/media
    /// conversion like `tools`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<String>,
    /// OpenAI `parallel_tool_calls`: llama.cpp's template and grammar allow more than one call in
    /// one answer (false when the request did not send it, as llama-server)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parallel_tool_calls: bool,
    /// OpenAI `stop`: the answer ends before the first of these strings; empty = none
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stop: Vec<String>,
    /// OpenAI `logit_bias` as (token id, bias) pairs, checked by the API; empty = none
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub logit_bias: Vec<(i32, f32)>,
}

impl ChatEnvelope {
    pub fn to_prompt(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

impl<Content> ChatEnvelope<Content> {
    /// Changes message representation while retaining all request generation options.
    /// Typed media envelopes deliberately have no legacy string `to_prompt` method.
    pub async fn try_map_messages<Next, Error, Future>(
        self,
        transform: impl FnOnce(Vec<ChatMessage<Content>>) -> Future,
    ) -> Result<ChatEnvelope<Next>, Error>
    where
        Future: std::future::Future<Output = Result<Vec<ChatMessage<Next>>, Error>>,
    {
        let messages = transform(self.messages).await?;
        Ok(ChatEnvelope {
            messages,
            samplers: self.samplers,
            think_mode: self.think_mode,
            reasoning_effort: self.reasoning_effort,
            reasoning_budget_message: self.reasoning_budget_message,
            chat_template_kwargs: self.chat_template_kwargs,
            grammar: self.grammar,
            response_format: self.response_format,
            tools: self.tools,
            tool_choice: self.tool_choice,
            parallel_tool_calls: self.parallel_tool_calls,
            stop: self.stop,
            logit_bias: self.logit_bias,
        })
    }
}

/// How the answer is constrained: a GBNF grammar as given, or a JSON schema (llama-server's
/// `grammar` and `response_format`)
#[derive(Debug, Clone, PartialEq)]
pub enum OutputConstraint {
    Gbnf(String),
    JsonSchema(serde_json::Value),
}

impl OutputConstraint {
    /// From a request's `grammar` (wins) and `response_format`: `{"type": "json_object"}` (any
    /// object, or its `schema`), `{"type": "json_schema", "json_schema": {"schema": …}}` (OpenAI),
    /// also with the schema directly under `json_schema`. `text` and unknown types: none.
    pub fn from_request(
        grammar: Option<&str>,
        response_format: Option<&serde_json::Value>,
    ) -> Option<Self> {
        if let Some(grammar) = grammar.filter(|g| !g.trim().is_empty()) {
            return Some(Self::Gbnf(grammar.to_string()));
        }
        let format = response_format?;
        let schema = match format.get("type").and_then(|t| t.as_str()) {
            Some("json_object") => format.get("schema").cloned().unwrap_or_default(),
            Some("json_schema") => {
                let spec = format.get("json_schema")?;
                spec.get("schema").cloned().unwrap_or_else(|| spec.clone())
            }
            _ => return None,
        };
        // An absent or empty schema means any object (server-common.cpp, "an absent or empty
        // schema means any object"); llama.cpp's template layer builds no grammar for `{}`
        Some(Self::JsonSchema(match schema {
            serde_json::Value::Null => serde_json::json!({ "type": "object" }),
            serde_json::Value::Object(map) if map.is_empty() => serde_json::json!({ "type": "object" }),
            other => other,
        }))
    }
}

/// Tokens kept free for the answer when a prompt is fitted into the context: the request's
/// `max_tokens` (callers without one pass `n_ctx`), at most a quarter of the context (256..2048).
pub fn answer_reserve(max_tokens: usize, n_ctx: usize) -> usize {
    max_tokens.min((n_ctx / 4).clamp(256, 2048)).max(1)
}

/// Share of the context a mode frees at least each time; `None` = Off or Auto (decided per case).
fn mode_share(mode: ContextShiftingMode, n_ctx: usize) -> Option<usize> {
    let share = |f: f64| (n_ctx as f64 * f) as usize;
    match mode {
        ContextShiftingMode::Minimal => Some(share(0.05)),
        ContextShiftingMode::Standard => Some(share(0.10)),
        ContextShiftingMode::Aggressive => Some(share(0.25)),
        ContextShiftingMode::Extreme => Some(share(0.50)),
        ContextShiftingMode::Auto | ContextShiftingMode::Off => None,
    }
}

/// Prompt tokens to free when a conversation does not fit (`overflow` > 0); `None` = Off, where the
/// request fails like llama-server's "exceeds the available context size". Auto frees only the
/// overflow when the KV cache can shift (`llama_memory_can_shift`: the rest of the old prompt is then
/// reused without a new prefill), else a quarter of the context so the next turns reuse the cache.
pub fn tokens_to_free(
    mode: ContextShiftingMode,
    n_ctx: usize,
    overflow: usize,
    can_shift: bool,
) -> Option<usize> {
    let at_least = match mode {
        ContextShiftingMode::Off => return None,
        ContextShiftingMode::Auto if can_shift => 0,
        ContextShiftingMode::Auto => n_ctx / 4,
        _ => mode_share(mode, n_ctx).unwrap_or(0),
    };
    Some(at_least.max(overflow))
}

/// Tokens a context shift discards during generation once the context is full (`n_left` = tokens
/// after the kept start). `None` = Off: generation stops like llama-server without `--context-shift`.
/// Auto discards half, llama-server's default `n_discard`.
pub fn shift_discard(mode: ContextShiftingMode, n_ctx: usize, n_left: usize) -> Option<usize> {
    if mode == ContextShiftingMode::Off || n_left < 2 {
        return None;
    }
    let n_discard = mode_share(mode, n_ctx).unwrap_or(n_left / 2);
    Some(n_discard.clamp(1, n_left - 1))
}

/// Oldest messages to drop so at least `target` tokens are freed. Whole turns go: dropping starts after
/// the system message and stops at a user message, so the kept history never opens with an answer or a
/// tool result. The current request (the last user message, with the steps after it) always stays: a
/// model that has lost it does not know what it is doing. `messages` = (role, tokens); returns
/// (messages, tokens).
pub fn oldest_turns_to_drop(messages: &[(&str, usize)], target: usize) -> (usize, usize) {
    let start = usize::from(
        messages
            .first()
            .is_some_and(|(role, _)| role.eq_ignore_ascii_case("system")),
    );
    let last = messages
        .iter()
        .rposition(|(role, _)| role.eq_ignore_ascii_case("user"))
        .unwrap_or(messages.len().saturating_sub(1));
    let (mut end, mut freed) = (start, 0);
    while end < last && (freed < target || !messages[end].0.eq_ignore_ascii_case("user")) {
        freed += messages[end].1;
        end += 1;
    }
    (end.saturating_sub(start), freed)
}

/// What takes the place of a tool result of an earlier turn when the context is short
pub const EARLIER_RESULT_NOTE: &str = "(This result was left out: the context was full. Run the tool again if it is needed.)";

/// Results this short are not worth replacing by the note
const EARLIER_RESULT_MIN_TOKENS: usize = 64;

/// The room to keep free when a prompt of `prompt_tokens` is fitted: `thinking_room` when what is
/// left without the earlier turns (the system message, the tools and the current request) leaves it,
/// else `answer_room`. Earlier turns are not given up for room that dropping them cannot make.
pub fn room_to_keep(messages: &[(&str, usize)], prompt_tokens: usize, n_ctx: usize, thinking_room: usize, answer_room: usize) -> usize {
    let start = usize::from(messages.first().is_some_and(|(role, _)| role.eq_ignore_ascii_case("system")));
    let current = messages.iter().rposition(|(role, _)| role.eq_ignore_ascii_case("user")).unwrap_or(start).max(start);
    let earlier: usize = messages[start..current].iter().map(|(_, tokens)| tokens).sum();
    if prompt_tokens.saturating_sub(earlier) + thinking_room <= n_ctx {
        thinking_room
    } else {
        answer_room
    }
}

/// The oldest long tool result of an earlier turn. It goes before the turn does: what was asked and
/// answered is kept longer than what a tool returned on the way.
pub fn oldest_earlier_result(messages: &[(&str, usize)]) -> Option<usize> {
    let current = messages.iter().rposition(|(role, _)| role.eq_ignore_ascii_case("user"))?;
    messages[..current].iter().position(|(role, tokens)| role.eq_ignore_ascii_case("tool") && *tokens > EARLIER_RESULT_MIN_TOKENS)
}

/// Ends a tool result of the current request that was shortened because the context is short. The
/// call stays, so the model still sees which steps it has done and does not run them again.
pub const STEP_RESULT_NOTE: &str = "[The rest of this result was left out to make room. The call already ran: do not run it again.]";

/// Takes the place of a tool result of the current request that a later call returned again
pub const SAME_RESULT_NOTE: &str = "[Same result as a later call below.]";

/// Characters a shortened result keeps from its start, where results usually say what matters
const STEP_RESULT_HEAD_CHARS: usize = 240;

/// One tool result of the current request, outside its newest step, made shorter, as (index, new
/// content); `None` when none is worth it. First the older copy of a result a later call returned again,
/// which loses nothing, then the longest result, cut to its start. Results are shortened before whole
/// steps go: without the calls a model forgets what it has done and repeats the same steps, and without
/// any of the results it answers from nothing. `messages` = (role, content).
pub fn shorten_a_step_result(messages: &[(String, String)]) -> Option<(usize, String)> {
    let first = messages.iter().rposition(|(role, _)| role.eq_ignore_ascii_case("user"))? + 1;
    let newest = messages.iter().rposition(|(role, _)| !role.eq_ignore_ascii_case("tool"))?;
    let is_result = |at: usize| messages[at].0.eq_ignore_ascii_case("tool");
    let results: Vec<usize> = (first..newest)
        .filter(|at| is_result(*at) && messages[*at].1 != SAME_RESULT_NOTE && !messages[*at].1.ends_with(STEP_RESULT_NOTE))
        .collect();
    let repeated = results.iter().copied().find(|at| {
        messages[*at].1.chars().count() > SAME_RESULT_NOTE.len() && (at + 1..messages.len()).any(|later| is_result(later) && messages[later].1 == messages[*at].1)
    });
    if let Some(at) = repeated {
        return Some((at, SAME_RESULT_NOTE.to_string()));
    }
    let longest = results
        .into_iter()
        .filter(|at| messages[*at].1.chars().count() > STEP_RESULT_HEAD_CHARS + STEP_RESULT_HEAD_CHARS / 2)
        .max_by_key(|at| (messages[*at].1.len(), std::cmp::Reverse(*at)))?;
    let content = &messages[longest].1;
    // JSON keeps its values, not its start: a result often opens with fields about the call itself,
    // and what it found comes after them
    let head: String = match json_values(content) {
        Some(values) => values.chars().take(2 * STEP_RESULT_HEAD_CHARS).collect(),
        None => content.chars().take(STEP_RESULT_HEAD_CHARS).collect(),
    };
    Some((longest, format!("{head}\n{STEP_RESULT_NOTE}")))
}

/// The text and number values of a JSON text, each once, in order, as `key: value`; `true`,
/// `false` and `null` say little and are left out. A note the client added after the JSON
/// (`\n\n[...]`) is dropped. `None` when the text is not JSON.
fn json_values(text: &str) -> Option<String> {
    fn walk(key: &str, value: &serde_json::Value, seen: &mut std::collections::HashSet<String>, out: &mut Vec<String>) {
        let shown = match value {
            serde_json::Value::Object(map) => {
                map.iter().for_each(|(k, v)| walk(k, v, seen, out));
                return;
            }
            serde_json::Value::Array(items) => {
                items.iter().for_each(|v| walk(key, v, seen, out));
                return;
            }
            serde_json::Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => return,
        };
        if seen.insert(shown.clone()) {
            out.push(if key.is_empty() { shown } else { format!("{key}: {shown}") });
        }
    }
    let json = match serde_json::from_str::<serde_json::Value>(text.trim()) {
        Ok(value) => value,
        Err(_) => serde_json::from_str(text[..text.rfind("\n\n[")?].trim()).ok()?,
    };
    if !(json.is_object() || json.is_array()) {
        return None;
    }
    let (mut seen, mut out) = (std::collections::HashSet::new(), Vec::new());
    walk("", &json, &mut seen, &mut out);
    Some(out.join("; "))
}

/// When no earlier turn is left to drop: the oldest whole steps of the current request (an answer with
/// its tool results) so at least `target` tokens are freed. The request and its newest step stay.
/// Returns (index of the first message to drop, messages, tokens).
pub fn oldest_steps_to_drop(messages: &[(&str, usize)], target: usize) -> (usize, usize, usize) {
    let first = messages
        .iter()
        .rposition(|(role, _)| role.eq_ignore_ascii_case("user"))
        .map_or(messages.len(), |at| at + 1);
    // Where each step starts: an answer, and the tool results after it belong to it
    let starts: Vec<usize> = (first..messages.len())
        .filter(|at| !messages[*at].0.eq_ignore_ascii_case("tool"))
        .collect();
    let Some(&newest) = starts.last() else {
        return (first, 0, 0);
    };
    let (mut end, mut freed) = (first, 0);
    for next in starts.iter().skip(1).copied().chain(std::iter::once(newest)) {
        if freed >= target || end >= newest {
            break;
        }
        freed += messages[end..next].iter().map(|(_, tokens)| tokens).sum::<usize>();
        end = next;
    }
    (first, end - first, freed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_constraints_follow_llama_server() {
        use serde_json::json;
        assert_eq!(
            OutputConstraint::from_request(
                Some("root ::= \"a\""),
                Some(&json!({"type": "json_object"}))
            ),
            Some(OutputConstraint::Gbnf("root ::= \"a\"".into()))
        );
        assert_eq!(
            OutputConstraint::from_request(None, Some(&json!({"type": "json_object"}))),
            Some(OutputConstraint::JsonSchema(json!({"type": "object"})))
        );
        let schema = json!({"type": "object", "properties": {"title": {"type": "string"}}});
        assert_eq!(
            OutputConstraint::from_request(
                None,
                Some(
                    &json!({"type": "json_schema", "json_schema": {"name": "card", "schema": schema}})
                )
            ),
            Some(OutputConstraint::JsonSchema(schema.clone()))
        );
        assert_eq!(
            OutputConstraint::from_request(
                None,
                Some(&json!({"type": "json_schema", "json_schema": schema}))
            ),
            Some(OutputConstraint::JsonSchema(schema))
        );
        assert_eq!(
            OutputConstraint::from_request(Some("  "), Some(&json!({"type": "text"}))),
            None
        );
        assert_eq!(OutputConstraint::from_request(None, None), None);
        // Empty schema = any object, as llama-server
        assert_eq!(
            OutputConstraint::from_request(None, Some(&json!({"type": "json_schema", "json_schema": {"name": "x", "schema": {}}}))),
            Some(OutputConstraint::JsonSchema(json!({"type": "object"})))
        );
    }

    #[test]
    fn whole_turns_are_dropped_after_the_system_message() {
        let msgs = [
            ("system", 50),
            ("user", 1000),
            ("assistant", 1000),
            ("user", 300),
            ("assistant", 300),
            ("user", 10),
        ];
        // 1 token over: the first user turn and its answer go together
        assert_eq!(oldest_turns_to_drop(&msgs, 1), (2, 2000));
        // More than one turn: dropping stops at the next user message
        assert_eq!(oldest_turns_to_drop(&msgs, 2100), (4, 2600));
        // Never the last message
        assert_eq!(oldest_turns_to_drop(&msgs, 100_000), (4, 2600));
    }

    #[test]
    fn earlier_turns_are_not_given_up_for_room_that_cannot_be_made() {
        let small = [("system", 100), ("user", 10), ("assistant", 3000), ("user", 20)];
        assert_eq!(room_to_keep(&small, 3130, 8192, 4096, 2048), 4096);
        let large = [("system", 4700), ("user", 10), ("assistant", 1000), ("user", 20)];
        assert_eq!(room_to_keep(&large, 5730, 8192, 4096, 2048), 2048);
        // The tool schemas are in the prompt, in no message: they stay too
        assert_eq!(room_to_keep(&small, 7130, 8192, 4096, 2048), 2048);
        // The steps of the current request count, the earlier turn does not
        let steps = [("system", 100), ("user", 5000), ("user", 20), ("assistant", 10), ("tool", 4000)];
        assert_eq!(room_to_keep(&steps, 9130, 8192, 4096, 2048), 2048);
        assert_eq!(room_to_keep(&steps[..3], 5120, 8192, 4096, 2048), 4096);
    }

    #[test]
    fn a_long_earlier_result_goes_before_its_turn() {
        let msgs = [("system", 100), ("user", 10), ("tool", 20), ("assistant", 10), ("tool", 900), ("assistant", 10), ("user", 20), ("assistant", 10), ("tool", 800)];
        assert_eq!(oldest_earlier_result(&msgs), Some(4));
        // The current request's results stay, and a short one is not worth replacing
        assert_eq!(oldest_earlier_result(&[("user", 20), ("assistant", 10), ("tool", 800)]), None);
        assert_eq!(oldest_earlier_result(&msgs[..4]), None);
    }

    #[test]
    fn a_long_step_result_goes_before_its_step() {
        let msgs = [("system", 100), ("user", 20), ("assistant", 10), ("tool", 30), ("assistant", 10), ("tool", 700), ("assistant", 10), ("tool", 900)];
        // The oldest long result; a short one and the newest step's result stay
        let msgs: Vec<(String, String)> = msgs.iter().map(|(role, n)| (role.to_string(), "x".repeat(*n))).collect();
        // The longest result, cut to its start; a short one and the newest step's result stay
        let (at, cut) = shorten_a_step_result(&msgs).unwrap();
        assert_eq!(at, 5);
        assert!(cut.starts_with(&"x".repeat(240)) && cut.ends_with(STEP_RESULT_NOTE) && cut.len() < 700);
        assert_eq!(shorten_a_step_result(&msgs[..6]), None);
        // A shortened result is not shortened again
        let mut done = msgs.clone();
        done[5].1 = cut;
        assert_eq!(shorten_a_step_result(&done), None);
        let current = |n: usize| vec![("user".to_string(), String::new()), ("assistant".to_string(), String::new()), ("tool".to_string(), "x".repeat(n))];
        assert_eq!(shorten_a_step_result(&current(800)), None);
        // The older copy of a result returned again goes first, even when it is short
        let mut same = msgs.clone();
        same[3].1 = "y".repeat(100);
        same[7].1 = "y".repeat(100);
        assert_eq!(shorten_a_step_result(&same), Some((3, SAME_RESULT_NOTE.to_string())));
        // A JSON result keeps its values, also those after a long opening about the call itself
        let mut json = msgs.clone();
        let flags: String = (0..40).map(|i| format!("\"flag{i}\":false,")).collect();
        json[5].1 = format!("{{{flags}\"messages\":[{{\"text\":\"cart failed to load\",\"type\":\"error\"}},{{\"text\":\"cart failed to load\",\"type\":\"error\"}}],\"status\":404}}");
        let (_, cut) = shorten_a_step_result(&json).unwrap();
        assert!(cut.starts_with("text: cart failed to load; type: error; status: 404\n"), "{cut}");
    }

    #[test]
    fn the_current_request_is_never_dropped_while_tools_run() {
        let msgs = [
            ("system", 100),
            ("user", 10),
            ("assistant", 10),
            ("user", 20),
            ("assistant", 10),
            ("tool", 500),
            ("assistant", 10),
            ("tool", 300),
        ];
        // The earlier turn goes; the request of this turn stays, however much is asked for
        assert_eq!(oldest_turns_to_drop(&msgs, 100_000), (2, 20));
        // Nothing earlier left: its oldest step goes, with its result, and the newest stays
        let current = &msgs[..1].iter().chain(&msgs[3..]).copied().collect::<Vec<_>>();
        assert_eq!(oldest_turns_to_drop(current, 100), (0, 0));
        assert_eq!(oldest_steps_to_drop(current, 100), (2, 2, 510));
        assert_eq!(oldest_steps_to_drop(current, 100_000), (2, 2, 510));
        // One step only: it stays
        assert_eq!(oldest_steps_to_drop(&msgs[..2], 100), (2, 0, 0));
        assert_eq!(oldest_steps_to_drop(&[("user", 5), ("assistant", 5), ("tool", 5)], 100), (1, 0, 0));
    }

    #[test]
    fn a_tool_result_is_never_left_without_its_call() {
        let msgs = [
            ("user", 10),
            ("assistant", 10),
            ("tool", 500),
            ("assistant", 10),
            ("user", 5),
        ];
        assert_eq!(oldest_turns_to_drop(&msgs, 15), (4, 530));
    }

    #[test]
    fn modes_choose_how_much_to_free() {
        use ContextShiftingMode::*;
        assert_eq!(tokens_to_free(Off, 4096, 100, true), None);
        assert_eq!(tokens_to_free(Auto, 4096, 100, true), Some(100));
        assert_eq!(tokens_to_free(Auto, 4096, 100, false), Some(1024));
        assert_eq!(tokens_to_free(Minimal, 4096, 100, true), Some(204));
        assert_eq!(tokens_to_free(Extreme, 4096, 100, true), Some(2048));
        assert_eq!(tokens_to_free(Minimal, 4096, 3000, true), Some(3000));
    }

    #[test]
    fn shift_discards_like_llama_server() {
        use ContextShiftingMode::*;
        assert_eq!(shift_discard(Off, 4096, 4000), None);
        assert_eq!(shift_discard(Auto, 4096, 4000), Some(2000));
        assert_eq!(shift_discard(Standard, 4096, 4000), Some(409));
        assert_eq!(shift_discard(Extreme, 4096, 1000), Some(999));
        assert_eq!(shift_discard(Auto, 4096, 1), None);
    }

    #[test]
    fn answer_reserve_follows_max_tokens_within_a_quarter() {
        assert_eq!(answer_reserve(100, 4096), 100);
        assert_eq!(answer_reserve(4096, 4096), 1024);
        assert_eq!(answer_reserve(32768, 32768), 2048);
        assert_eq!(answer_reserve(2048, 512), 256);
    }

    #[test]
    fn envelope_has_the_engine_keys() {
        let env = ChatEnvelope {
            messages: vec![ChatMessage::new("user", "hi")],
            samplers: SamplerDefaults::default(),
            think_mode: "auto".into(),
            reasoning_effort: ThinkingBudget::Low,
            reasoning_budget_message: None,
            chat_template_kwargs: None,
            grammar: None,
            response_format: None,
            tools: None,
            tool_choice: None,
            parallel_tool_calls: false,
            stop: Vec::new(),
            logit_bias: Vec::new(),
        };
        let v: serde_json::Value = serde_json::from_str(&env.to_prompt()).unwrap();
        assert_eq!(v["messages"][0]["content"], "hi");
        assert_eq!(v["think_mode"], "auto");
        assert_eq!(v["reasoning_effort"], "low");
        assert!(v["samplers"]["temp"].is_null());
        assert!(v.get("tools").is_none());
        let mut with_tools = env;
        with_tools.tools =
            Some(serde_json::json!([{"type":"function","function":{"name":"read_file"}}]));
        let v: serde_json::Value = serde_json::from_str(&with_tools.to_prompt()).unwrap();
        assert_eq!(v["tools"][0]["function"]["name"], "read_file");
        assert!(v.get("tool_choice").is_none());
        with_tools.tool_choice = Some("required".into());
        let v: serde_json::Value = serde_json::from_str(&with_tools.to_prompt()).unwrap();
        assert_eq!(v["tool_choice"], "required");
    }
}
