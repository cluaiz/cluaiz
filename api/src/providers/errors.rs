//! A provider's failures in plain words, and what kind each is: the kind decides whether a
//! request is sent again (`retry.rs`), made smaller, or the error goes to the person.

use cluaiz_core::providers::{redact, Target};
use serde_json::Value;

/// The words every context overflow carries, from the Engine and from a provider
pub const CONTEXT_FULL: &str = "exceeds the available context";

/// What went wrong at a provider
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The key was refused (401, 403)
    Key,
    /// No such model (404)
    NoModel,
    /// Too many requests for now (429): worth waiting for
    RateLimited,
    /// One request exceeds the provider's token rate budget even with an empty window.
    TokenRateExceeded,
    /// A spending cap, quota or billing limit: waiting does not help
    Quota,
    /// The request does not fit the model's context
    ContextFull,
    /// The provider is busy or failed on its side (5xx, 529, "overloaded"): worth one more try
    Busy,
    /// Anything else (a request the provider does not take, and the like)
    Other,
}

/// The kind of a failed answer, from its status and the body's error: the provider's error code
/// first, then the words of its message. Only `error.code` / `error.type`, `error.message` and a
/// proxy's `error.metadata.raw` are read, never other fields (`failed_generation` holds model
/// output that may say "context"). `error_message` and the retry in `chat.rs` both use it on the
/// same body, so the words the person reads and what the Engine does always agree.
pub fn classify(status: u16, body: &str) -> Failure {
    let codes = error_codes(body);
    let has = |code: &str| codes.iter().any(|c| c == code);
    // OpenAI's `insufficient_quota` is an empty balance whatever the status: waiting never helps
    if has("insufficient_quota") {
        return Failure::Quota;
    }
    // A JSON body is read only through its error; the whole body only when it is not JSON
    let text = match serde_json::from_str::<Value>(body) {
        Ok(_) => provider_text(body).unwrap_or_default(),
        Err(_) => body.to_string(),
    };
    // Words are matched in the message, never in links (Groq's per-minute limit links to its
    // billing page, Gemini's errors link to pages whose address may say "context")
    let words: String = text
        .to_lowercase()
        .split_whitespace()
        .filter(|w| !w.contains("://"))
        .collect::<Vec<_>>()
        .join(" ");
    // A limit per minute or day passes; a spending cap or an empty balance does not
    let passes = [
        "per minute",
        "per day",
        "per second",
        "try again in",
        "retry in",
        "please retry",
        "(tpm)",
        "(rpm)",
        "(tpd)",
        "(rpd)",
    ]
    .iter()
    .any(|w| words.contains(w));
    let quota = !passes
        && [
            "spending cap",
            "quota",
            "insufficient balance",
            "credit balance",
            "billing hard limit",
            "payment required",
        ]
        .iter()
        .any(|w| words.contains(w));
    // The provider's own code says it best when the body has one: Groq's per-minute budget is
    // `rate_limit_exceeded` even on a 413 whose message says "Request too large"; OpenAI's and
    // llama-server's full context are `context_length_exceeded` / `exceed_context_size_error`
    if matches!(status, 400 | 413) {
        if has("rate_limit_exceeded") {
            return if quota { Failure::Quota } else { Failure::TokenRateExceeded };
        }
        if has("context_length_exceeded") || has("exceed_context_size_error") {
            return Failure::ContextFull;
        }
    }
    // OpenAI sends a request that is larger than the whole per-minute budget as a 429
    // ("Request too large for gpt-4o ... on tokens per min (TPM): Limit 30000, Requested 50000"):
    // waiting never lets it through, so it is not retried
    let tpm_unit = words.split(|c: char| !c.is_alphanumeric()).any(|unit| matches!(unit, "tpm" | "itpm" | "otpm"));
    if status == 429 && !quota && words.contains("request too large") && (words.contains("tokens per min") || tpm_unit) {
        return Failure::TokenRateExceeded;
    }
    match status {
        401 | 403 => Failure::Key,
        404 => Failure::NoModel,
        402 => Failure::Quota,
        429 if quota => Failure::Quota,
        429 => Failure::RateLimited,
        400 | 413 if words.contains("tokens per minute") || words.contains("tokens per second") || tpm_unit => {
            Failure::TokenRateExceeded
        }
        // A specific code that is not a context code (`invalid_function_parameters`,
        // `string_above_max_length`, `tool_use_failed`) names another cause, whatever the words
        400 | 413 if codes.iter().all(|code| generic(code)) && context_full(&words) => {
            Failure::ContextFull
        }
        500..=599 => Failure::Busy,
        _ if words.contains("overloaded") => Failure::Busy,
        _ => Failure::Other,
    }
}

/// Codes and types that say only "a bad request", leaving the cause to the message
const GENERIC_CODES: &[&str] = &[
    "invalid_request_error",
    "bad_request",
    "invalid_argument",
    "invalid_request",
    "badrequesterror",
    "bad_request_error",
];

/// A code that says only "a bad request": a listed one, a status as text (LiteLLM's `"400"`), or
/// an empty type (`"None"`, `"null"`, `"error"`)
fn generic(code: &str) -> bool {
    GENERIC_CODES.contains(&code) || matches!(code, "none" | "null" | "error") || (!code.is_empty() && code.chars().all(|c| c.is_ascii_digit()))
}

/// The `error` object of a JSON error body; a list of errors (Gemini) gives its first. A body
/// that is itself the error (vLLM: `{"object":"error","message":...}`, FastAPI: `{"detail":...}`)
/// is its own.
fn error_of(value: &Value) -> Option<&Value> {
    let value = value.as_array().and_then(|list| list.first()).unwrap_or(value);
    value.get("error").or_else(|| message_of(value).map(|_| value))
}

/// `error.message` of an error (FastAPI: `detail`), or the error itself when it is a string
fn message_of(error: &Value) -> Option<String> {
    ["message", "detail"].iter().find_map(|field| error.get(*field).and_then(Value::as_str)).or_else(|| error.as_str()).map(str::to_owned)
}

/// A proxy's `error.metadata.raw` (OpenRouter puts the upstream answer there): a JSON error in
/// it, as a string or a value, gives its own error; plain text is the upstream message
fn raw_of(error: &Value) -> Option<Value> {
    match error.get("metadata")?.get("raw")? {
        Value::String(text) => Some(serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.clone()))),
        Value::Null => None,
        other => Some(other.clone()),
    }
}

/// `error.message` of a JSON error body, followed by the message of a proxy's `metadata.raw`
fn provider_text(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = error_of(&value)?;
    let message = message_of(error);
    let raw = raw_of(error).and_then(|raw| match &raw {
        Value::String(text) => Some(text.clone()),
        other => error_of(other).and_then(message_of),
    });
    match (message, raw) {
        (Some(message), Some(raw)) => Some(format!("{message}: {raw}")),
        (message, raw) => message.or(raw),
    }
}

/// `error.code` and `error.type` (those that are text) of a JSON error body and of a proxy's
/// `metadata.raw`, lowercased
fn error_codes(body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let codes = |error: &Value| -> Vec<String> {
        ["code", "type"].iter().filter_map(|field| error.get(*field).and_then(Value::as_str)).map(str::to_lowercase).collect()
    };
    let Some(error) = error_of(&value) else { return Vec::new() };
    let mut found = codes(error);
    if let Some(raw) = raw_of(error) {
        found.extend(error_of(&raw).map(codes).unwrap_or_default());
    }
    found
}

/// The words of a context overflow. "too long" and the like count only about the request
/// ("prompt is too long", "reduce the length of the messages"), never about a name or a field
/// ("string too long. Expected a string with maximum length 64").
fn context_full(words: &str) -> bool {
    let named = [
        "context length",
        "context window",
        "context size",
        "maximum context",
        "maximum number of tokens",
        "input token count",
        "context limit",
        "exceed context",
        "exceeds context",
        "context too long",
        "context too large",
        "context is too long",
        "context is too large",
        CONTEXT_FULL,
    ]
    .iter()
    .any(|w| words.contains(w));
    let size = ["too long", "too large", "maximum length", "reduce the length"].iter().any(|w| words.contains(w));
    let request = ["token", "prompt", "input", "messages"].iter().any(|w| words.contains(w));
    named || (size && request)
}

/// The most characters of the provider's own words kept in an error
const DETAIL_CHARS: usize = 400;

/// A failed provider answer in plain words. A context overflow says "exceeds the available
/// context", as the Engine's own error does, so callers that make room for it work the same.
pub fn error_message(target: &Target, status: u16, body: &str, key: Option<&str>) -> String {
    // Redacted whole, then cut, so no piece of a key is left at the cut
    let detail = provider_text(body).unwrap_or_else(|| body.to_string());
    let detail: String = redact(detail.trim(), key).chars().take(DETAIL_CHARS).collect();
    let name = target.full_name();
    let what = match classify(status, body) {
        // Signed in, but the account may not use this model (AWS and Google say "not authorized")
        Failure::Key if detail.contains("not authorized to perform") || detail.contains("PERMISSION_DENIED") => {
            format!("{} accepted the sign-in but this account may not use '{}' ({status}); give it access at the provider", target.provider, target.model)
        }
        Failure::Key => format!("{} refused the key ({status}); check it with `cluaiz provider test {}`", target.provider, target.provider),
        // A provider can list a model it no longer serves to this key (NVIDIA lists retired ones)
        Failure::NoModel => format!("{} does not serve the model '{}' to this key ({status}), even when its model list shows it; pick another from `cluaiz provider models {}`", target.provider, target.model, target.provider),
        Failure::TokenRateExceeded => format!("{} token rate limit exceeded ({status}); reduce the request size or use another model", target.provider),
        Failure::RateLimited => format!("{} is rate limiting this key ({status}); wait, or use another model", target.provider),
        Failure::Quota => format!("{} stopped this key at its spending or quota limit ({status}); raise the limit at the provider, or use another model", target.provider),
        Failure::ContextFull => format!("the request {CONTEXT_FULL} of {name} ({status})"),
        Failure::Busy => format!("{} is busy or failed on its side ({status}); try again shortly", target.provider),
        Failure::Other => format!("{} answered {status}", target.provider),
    };
    if detail.is_empty() {
        what
    } else {
        format!("{what}: {detail}")
    }
}

/// A connection error without the key (reqwest names only the URL)
pub fn send_error(target: &Target, error: &reqwest::Error, key: Option<&str>) -> String {
    if error.is_timeout() {
        return format!(
            "{} did not answer in time at {}: the model '{}' may be busy or slow there; try again shortly",
            target.provider, target.config.base_url, target.model
        );
    }
    redact(
        &format!(
            "{} did not answer at {}: {error}",
            target.provider, target.config.base_url
        ),
        key,
    )
}

/// The provider refused a call because the function was not in `tools`
pub(super) fn tool_call_refused(body: &str) -> bool {
    let lower = body.to_lowercase();
    lower.contains("tool_use_failed")
        || lower.contains("tool call validation failed")
        || lower.contains("not in request.tools")
}

/// The model cannot stop thinking and the provider refused the request that asked it to
/// ("Reasoning is mandatory for this endpoint and cannot be disabled")
pub(super) fn thinking_required(status: u16, body: &str) -> bool {
    let lower = body.to_lowercase();
    matches!(status, 400 | 422)
        && (lower.contains("reasoning") || lower.contains("thinking"))
        && [
            "mandatory",
            "cannot be disabled",
            "can't be disabled",
            "can not be disabled",
            "cannot be turned off",
            "cannot disable",
            "must be enabled",
            "always on",
            "is required",
        ]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

/// The call(s) the model made, from the refusal (`failed_generation`), in the Engine's
/// `<tool_call>` form: JSON, or Llama's `<function=name>{...}</function>`; None when the refusal
/// carries neither
pub(super) fn refused_calls(body: &str) -> Option<String> {
    let error: Value = serde_json::from_str(body).ok()?;
    let failed = error.pointer("/error/failed_generation")?.as_str()?.trim();
    if failed.contains("<function=") {
        return llama_calls(failed);
    }
    let start = failed.find(['{', '['])?;
    let value: Value = serde_json::from_str(&failed[start..]).ok()?;
    let calls: Vec<Value> = match value {
        Value::Array(calls) => calls,
        call => vec![call],
    };
    let text: Vec<String> = calls
        .iter()
        .filter_map(|call| {
            let call = call.get("function").unwrap_or(call);
            let name = call.get("name")?.as_str()?;
            let arguments = match call.get("arguments").or_else(|| call.get("parameters")) {
                Some(Value::String(text)) => text.clone(),
                Some(arguments) => arguments.to_string(),
                None => "{}".into(),
            };
            Some(cluaiz_core::tool_calls::canonical_call(name, &arguments))
        })
        .collect();
    (!text.is_empty()).then(|| text.join("\n"))
}

/// Llama's calls: `<function=name>{"a": 1}</function>` (also `<function=name{...}>`), one or more
fn llama_calls(failed: &str) -> Option<String> {
    let calls: Vec<String> = failed
        .split("<function=")
        .skip(1)
        .filter_map(|piece| {
            let piece = piece.split("</function>").next().unwrap_or(piece);
            let end = piece.find(['>', '{', '(']).unwrap_or(piece.len());
            let name = piece[..end].trim();
            if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                return None;
            }
            let arguments = match (piece.find('{'), piece.rfind('}')) {
                (Some(open), Some(close)) if close > open => {
                    let value: Value = serde_json::from_str(&piece[open..=close]).ok()?;
                    value.to_string()
                }
                _ => "{}".into(),
            };
            Some(cluaiz_core::tool_calls::canonical_call(name, &arguments))
        })
        .collect();
    (!calls.is_empty()).then(|| calls.join("\n"))
}

/// Words a provider uses when it does not take a field
const REFUSAL_WORDS: [&str; 12] = [
    "unknown",
    "unrecognized",
    "not supported",
    "unsupported",
    "not allowed",
    "not permitted",
    "extra",
    "additional",
    "unexpected",
    "invalid",
    "does not match",
    "not available",
];

/// Which of the optional fields the Engine sent (`sent`) the provider says it does not take, from
/// its 400 or 422 answer: such a field is left out and the request sent again
pub(super) fn refused_field<'a>(status: u16, body: &str, sent: &[&'a str]) -> Option<&'a str> {
    if !matches!(status, 400 | 422) {
        return None;
    }
    let lower = body.to_lowercase();
    if !REFUSAL_WORDS.iter().any(|w| lower.contains(w)) {
        return None;
    }
    // The longest name first: `max_completion_tokens` before `max_tokens`
    let mut names: Vec<&'a str> = sent.to_vec();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.into_iter().find(|name| lower.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_core::providers::Provider;
    use serde_json::json;

    #[test]
    fn oversized_token_rate_request_preserves_history_and_does_not_retry() {
        for unit in ["input tokens per minute (ITPM)", "tokens per minute (TPM)", "(TPM)"] {
            let body = format!("Request too large for model on {unit}: Limit 7000, Requested 8719");
            let failure = classify(413, &body);
            assert_eq!(failure, Failure::TokenRateExceeded);
            assert_eq!(super::super::retry::wait_after(failure, 1, None), None);
            let message = error_message(&target(), 413, &body, None);
            assert!(message.contains("token rate limit") && message.contains("8719"));
            assert!(!message.contains(CONTEXT_FULL));
        }
        assert_eq!(classify(413, "Request too large: 8719 tokens, 7000 TPM limit"), Failure::TokenRateExceeded);
        assert_eq!(classify(413, "context too large"), Failure::ContextFull);
        assert_eq!(classify(429, "tokens per minute"), Failure::RateLimited);
    }

    #[test]
    fn provider_bodies_are_told_apart_by_their_code() {
        // Groq: the per-minute budget on a 413 that says "Request too large"
        let groq = r#"{"error":{"message":"Request too large for model `qwen/qwen3-32b` in organization `org_test` service tier `on_demand` on tokens per minute (TPM): Limit 6000, Requested 8719, please reduce your message size and try again. Need more tokens? Upgrade to Dev Tier today at https://console.groq.com/settings/billing","type":"tokens","code":"rate_limit_exceeded"}}"#;
        assert_eq!(classify(413, groq), Failure::TokenRateExceeded);
        let message = error_message(&target(), 413, groq, None);
        assert!(message.contains("token rate limit") && !message.contains(CONTEXT_FULL), "{message}");
        // The code alone decides, whatever the words
        assert_eq!(classify(413, r#"{"error":{"message":"Request too large","code":"rate_limit_exceeded"}}"#), Failure::TokenRateExceeded);
        // OpenAI: a real full context
        let openai = r#"{"error":{"message":"This model's maximum context length is 128000 tokens. However, your messages resulted in 130512 tokens. Please reduce the length of the messages.","type":"invalid_request_error","param":"messages","code":"context_length_exceeded"}}"#;
        assert_eq!(classify(400, openai), Failure::ContextFull);
        assert!(error_message(&target(), 400, openai, None).contains(CONTEXT_FULL));
        // llama-server (tools/server/server-common.cpp format_error_response)
        let llama = r#"{"error":{"code":400,"message":"request (9000 tokens) exceeds the available context size (8192 tokens), try increasing it","type":"exceed_context_size_error"}}"#;
        assert_eq!(classify(400, llama), Failure::ContextFull);
        // A spending cap stays a quota even with that code, on a 429 and on a 400 / 413
        assert_eq!(classify(429, r#"{"error":{"message":"You exceeded your current quota","code":"rate_limit_exceeded"}}"#), Failure::Quota);
        assert_eq!(classify(413, r#"{"error":{"message":"Request too large: you exceeded your current quota","code":"rate_limit_exceeded"}}"#), Failure::Quota);
    }

    #[test]
    fn the_message_and_the_retry_read_the_same_code() {
        // Code only, plain words: the person reads what the Engine does
        let rate = r#"{"error":{"message":"Request too large","code":"rate_limit_exceeded"}}"#;
        assert_eq!(classify(413, rate), Failure::TokenRateExceeded);
        let message = error_message(&target(), 413, rate, None);
        assert!(message.contains("token rate limit") && !message.contains(CONTEXT_FULL), "{message}");
        let full = r#"{"error":{"message":"Invalid request","code":"context_length_exceeded"}}"#;
        assert_eq!(classify(400, full), Failure::ContextFull);
        assert!(error_message(&target(), 400, full, None).contains(CONTEXT_FULL));
    }

    #[test]
    fn a_request_larger_than_the_per_minute_budget_is_not_retried_on_a_429() {
        let openai = r#"{"error":{"message":"Request too large for gpt-4o in organization org-test on tokens per min (TPM): Limit 30000, Requested 50000. The input or output tokens must be reduced in order to run successfully.","type":"tokens","param":null,"code":"rate_limit_exceeded"}}"#;
        let failure = classify(429, openai);
        assert_eq!(failure, Failure::TokenRateExceeded);
        assert_eq!(super::super::retry::wait_after(failure, 1, None), None);
        // An ordinary per-minute limit still waits
        let busy = r#"{"error":{"message":"Rate limit reached for gpt-4o on tokens per min (TPM): Limit 30000, Used 29000, Requested 2000. Please try again in 2s.","code":"rate_limit_exceeded"}}"#;
        assert_eq!(classify(429, busy), Failure::RateLimited);
    }

    #[test]
    fn a_proxy_error_is_read_from_its_upstream_body() {
        // OpenRouter puts the upstream answer in `metadata.raw`, as a string or as JSON
        let context = r#"{"error":{"code":400,"message":"Provider returned error","metadata":{"raw":"{\"error\":{\"message\":\"This model's maximum context length is 8192 tokens. However, you requested 9000 tokens.\"}}","provider_name":"Together"}}}"#;
        assert_eq!(classify(400, context), Failure::ContextFull);
        let message = error_message(&target(), 400, context, None);
        assert!(message.contains(CONTEXT_FULL) && message.contains("maximum context length"), "{message}");
        let context_json = r#"{"error":{"code":400,"message":"Provider returned error","metadata":{"raw":{"error":{"message":"maximum context length exceeded"}}}}}"#;
        assert_eq!(classify(400, context_json), Failure::ContextFull);
        // The upstream code decides as the provider's own would
        let coded = r#"{"error":{"code":400,"message":"Provider returned error","metadata":{"raw":"{\"error\":{\"message\":\"Invalid request\",\"code\":\"context_length_exceeded\"}}"}}}"#;
        assert_eq!(classify(400, coded), Failure::ContextFull);
        // A spending limit named only upstream is a quota, not a wait
        let quota = r#"{"error":{"code":429,"message":"Provider returned error","metadata":{"raw":"{\"error\":{\"message\":\"Your credit balance is too low to access the API.\"}}","provider_name":"Anthropic"}}}"#;
        let failure = classify(429, quota);
        assert_eq!(failure, Failure::Quota);
        assert_eq!(super::super::retry::wait_after(failure, 1, None), None);
        assert!(error_message(&target(), 429, quota, None).contains("spending or quota limit"));
        // Upstream words that only say "wait" stay a wait
        let wait = r#"{"error":{"code":429,"message":"Provider returned error","metadata":{"raw":"Rate limit reached. Please try again in 2s."}}}"#;
        assert_eq!(classify(429, wait), Failure::RateLimited);
    }

    /// Groq's refused call: `failed_generation` is the model's own output and may say "context"
    const REFUSED_CALL: &str = r#"{"error":{"message":"tool call validation failed: attempted to call tool 'read_file' which was not in request.tools","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"{\"name\": \"read_file\", \"arguments\": {\"path\": \"src/context.rs\", \"note\": \"the context is too long\"}}"}}"#;

    #[test]
    fn model_output_in_an_error_is_never_read_as_its_cause() {
        assert_ne!(classify(400, REFUSED_CALL), Failure::ContextFull);
        assert!(refused_calls(REFUSED_CALL).is_some());
        // The same body behind OpenRouter, as JSON in `metadata.raw`
        let inner: Value = serde_json::from_str(REFUSED_CALL).unwrap();
        let proxied = json!({"error": {"code": 400, "message": "Provider returned error", "metadata": {"raw": inner}}}).to_string();
        assert_ne!(classify(400, &proxied), Failure::ContextFull);
        let proxied_text = json!({"error": {"code": 400, "message": "Provider returned error", "metadata": {"raw": REFUSED_CALL}}}).to_string();
        assert_ne!(classify(400, &proxied_text), Failure::ContextFull);
        // Fields other than the message are not read
        let other_fields = r#"{"error":{"message":"Bad request","param":"context","details":"prompt is too long"}}"#;
        assert_eq!(classify(400, other_fields), Failure::Other);
        // A help link whose address says "context" is not a full context
        let gemini = r#"{"error":{"code":400,"message":"Invalid value at 'contents'. See https://ai.google.dev/gemini-api/docs/long-context for help.","status":"INVALID_ARGUMENT"}}"#;
        assert_eq!(classify(400, gemini), Failure::Other);
        let link_busy = r#"{"error":{"message":"Bad request, see https://example.com/overloaded-errors"}}"#;
        assert_eq!(classify(418, link_busy), Failure::Other);
    }

    #[test]
    fn a_free_tier_limit_that_says_retry_in_is_waited_for() {
        let gemini = r#"[{"error":{"code":429,"message":"You exceeded your current quota, please check your plan and billing details. For more information on this error, head to: https://ai.google.dev/gemini-api/docs/rate-limits. Please retry in 37.4s.","status":"RESOURCE_EXHAUSTED"}}]"#;
        let failure = classify(429, gemini);
        assert_eq!(failure, Failure::RateLimited);
        assert!(super::super::retry::wait_after(failure, 1, None).is_some());
    }

    #[test]
    fn the_providers_words_in_an_error_are_capped() {
        let long = format!(r#"{{"error":{{"message":"{}","metadata":{{"raw":"{}"}}}}}}"#, "a".repeat(600), "b".repeat(600));
        let message = error_message(&target(), 418, &long, None);
        let detail = message.split_once(": ").map(|(_, detail)| detail).unwrap_or("");
        assert_eq!(detail.chars().count(), DETAIL_CHARS, "{message}");
        let plain = "x".repeat(2000);
        assert!(error_message(&target(), 418, &plain, None).chars().count() < DETAIL_CHARS + 40);
    }

    #[test]
    fn a_full_context_is_told_by_its_words_and_not_by_a_name() {
        let full = [
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 210000 tokens > 200000 maximum"}}"#,
            r#"{"error":{"message":"This model's maximum context length is 128000 tokens. However, your messages resulted in 130000 tokens.","type":"invalid_request_error","param":"messages","code":null}}"#,
            r#"{"error":{"code":400,"message":"Provider returned error","metadata":{"raw":"maximum context length exceeded"}}}"#,
            r#"{"object":"error","message":"Prompt contains 40000 tokens and 0 draft tokens, too large for model with 32768 maximum context length","type":"invalid_request_error","param":null,"code":null}"#,
            r#"{"error":{"code":400,"message":"The input token count (1200000) exceeds the maximum number of tokens allowed (1048576).","status":"INVALID_ARGUMENT"}}"#,
            r#"{"object":"error","message":"This model's maximum context length is 4096 tokens. However, you requested 5000 tokens.","type":"BadRequestError","param":null,"code":400}"#,
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"input length and `max_tokens` exceed context limit: 188240 + 21333 > 200000, decrease input length or `max_tokens` and try again"}}"#,
            r#"{"error":{"message":"litellm.ContextWindowExceededError: litellm.BadRequestError: This model's maximum context length is 8192 tokens","type":"None","param":"None","code":"400"}}"#,
        ];
        for body in full {
            assert_eq!(classify(400, body), Failure::ContextFull, "{body}");
            assert!(error_message(&target(), 400, body, None).contains(CONTEXT_FULL), "{body}");
        }
        let not_full = [
            r#"{"error":{"message":"Invalid schema for function 'get_context': In context=('properties', 'path'), 'required' is required to be supplied","type":"invalid_request_error","param":"tools[0].function.parameters","code":"invalid_function_parameters"}}"#,
            r#"{"error":{"message":"Invalid 'tools[0].function.name': string too long. Expected a string with maximum length 64, but got a string with length 80 instead.","type":"invalid_request_error","param":"tools[0].function.name","code":"string_above_max_length"}}"#,
            r#"{"error":{"message":"Invalid 'tools[0].function.name': string too long. Expected a string with maximum length 64.","type":"invalid_request_error"}}"#,
            r#"{"error":{"message":"tool call validation failed: attempted to call tool 'read_context' which was not in request.tools","type":"invalid_request_error","code":"tool_use_failed"}}"#,
            r#"{"error":{"message":"the prompt is too long for this model","type":"invalid_request_error","code":"tool_use_failed"}}"#,
        ];
        // An empty code is not a generic one
        assert!(!generic(""));
        assert!(generic("400"));
        for body in not_full {
            assert_ne!(classify(400, body), Failure::ContextFull, "{body}");
        }
    }

    #[test]
    fn a_body_that_is_itself_the_error_gives_its_message() {
        let vllm = r#"{"object":"error","message":"The model `x` does not exist.","type":"NotFoundError","param":null,"code":404}"#;
        assert!(error_message(&target(), 404, vllm, None).ends_with(": The model `x` does not exist."));
        // JSON with no message is not read word by word
        assert_eq!(classify(400, r#"{"info":"prompt is too long, 9000 tokens"}"#), Failure::Other);
        // FastAPI's `detail` is the message
        assert_eq!(classify(400, r#"{"detail":"prompt is too long, 9000 tokens"}"#), Failure::ContextFull);
        assert_eq!(classify(413, r#"{"detail":"Request too large for model on tokens per minute (TPM): Limit 6000, Requested 9000"}"#), Failure::TokenRateExceeded);
        assert_eq!(classify(429, r#"{"detail":"quota exceeded"}"#), Failure::Quota);
        assert_eq!(classify(400, "prompt is too long, 9000 tokens"), Failure::ContextFull);
    }

    #[test]
    fn a_llama_style_refused_call_is_read() {
        let body = r#"{"error":{"message":"Failed to call a function. Please adjust your prompt.","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"<function=read_file>{\"path\": \"src/context.rs\"}</function> <function=list_dir{\"path\": \".\"}></function>"}}"#;
        assert!(tool_call_refused(body));
        let calls = refused_calls(body).unwrap();
        let (_, found) = cluaiz_core::tool_calls::split_calls(&calls);
        assert_eq!(found, vec![
            ("read_file".to_string(), "{\"path\":\"src/context.rs\"}".to_string()),
            ("list_dir".to_string(), "{\"path\":\".\"}".to_string()),
        ]);
        assert_ne!(classify(400, body), Failure::ContextFull);
    }

    #[test]
    fn insufficient_quota_alone_is_a_quota_on_any_status() {
        let body = r#"{"error":{"message":"Request failed","type":"insufficient_quota","code":"insufficient_quota"}}"#;
        for status in [400, 403, 413, 429, 500] {
            assert_eq!(classify(status, body), Failure::Quota, "status {status}");
        }
        assert!(error_message(&target(), 429, body, None).contains("spending or quota limit"));
    }

    fn target() -> Target {
        Target {
            provider: "groq".into(),
            config: Provider::new("https://api.groq.com/openai/v1"),
            model: "qwen/qwen3-32b".into(),
        }
    }

    #[test]
    fn errors_name_the_cause_and_never_the_key() {
        let key = "gsk_secretsecretsecret1234";
        let t = target();
        let refused = error_message(
            &t,
            401,
            &format!(r#"{{"error":{{"message":"Invalid API Key {key}"}}}}"#),
            Some(key),
        );
        assert!(refused.contains("refused the key") && !refused.contains("secretsecret"));
        let denied = error_message(&t, 403, r#"{"message":"User: arn:aws:iam::1:user/u is not authorized to perform: bedrock:InvokeModel on resource: x"}"#, None);
        assert!(denied.contains("accepted the sign-in") && denied.contains("bedrock:InvokeModel"), "{denied}");
        let long = error_message(
            &t,
            400,
            r#"{"error":{"message":"Please reduce the length of the messages or completion."}}"#,
            None,
        );
        assert!(long.contains("exceeds the available context"));
        assert!(error_message(&t, 429, "slow down", None).contains("rate limiting"));
        assert!(error_message(&t, 500, "", None).contains("busy or failed on its side (500)"));
        assert!(error_message(&t, 418, "", None).ends_with("answered 418"));
    }

    #[test]
    fn a_refused_call_is_passed_on_to_the_engine() {
        let body = r#"{"error":{"message":"tool call validation failed: attempted to call tool 'math_evaluate' which was not in request.tools","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"{\"name\": \"math_evaluate\", \"arguments\": {\"expression\": \"2**40\"}}"}}"#;
        assert!(tool_call_refused(body));
        let calls = refused_calls(body).unwrap();
        let (_, found) = cluaiz_core::tool_calls::split_calls(&calls);
        assert_eq!(
            found,
            vec![(
                "math_evaluate".to_string(),
                "{\"expression\":\"2**40\"}".to_string()
            )]
        );
        assert!(refused_calls(r#"{"error":{"message":"tool call validation failed","failed_generation":"I will call it"}}"#).is_none());
        assert!(!tool_call_refused(
            r#"{"error":{"message":"Invalid API Key"}}"#
        ));
    }

    #[test]
    fn each_failure_has_its_kind() {
        assert_eq!(
            classify(429, "Rate limit reached for model"),
            Failure::RateLimited
        );
        assert_eq!(
            classify(429, "Your project has exceeded its monthly spending cap"),
            Failure::Quota
        );
        // Groq's per-minute limit links to its billing page: still a limit that passes
        let groq = "Rate limit reached for model `openai/gpt-oss-20b` in organization `org_1` service tier `on_demand` on tokens per minute (TPM): Limit 8000, Used 6220, Requested 2883. Please try again in 8.27s. Need more tokens? Upgrade to Dev Tier today at https://console.groq.com/settings/billing";
        assert_eq!(classify(429, groq), Failure::RateLimited);
        assert_eq!(
            classify(
                429,
                "You exceeded your current quota, please check your plan and billing details."
            ),
            Failure::Quota
        );
        assert_eq!(classify(402, ""), Failure::Quota);
        assert_eq!(classify(503, "upstream"), Failure::Busy);
        assert_eq!(classify(529, "Overloaded"), Failure::Busy);
        assert_eq!(
            classify(400, "This model's maximum context length is 8192 tokens"),
            Failure::ContextFull
        );
        assert_eq!(classify(401, ""), Failure::Key);
        assert_eq!(classify(400, "bad"), Failure::Other);
        // Gemini answers with a list of errors
        let gemini = r#"[{"error":{"code":429,"message":"Your project has exceeded its monthly spending cap.","status":"RESOURCE_EXHAUSTED"}}]"#;
        assert!(error_message(&target(), 429, gemini, None).contains("spending or quota limit"));
    }

    #[test]
    fn a_refused_optional_field_is_named() {
        let sent = [
            "stream_options",
            "reasoning_effort",
            "max_completion_tokens",
            "temperature",
        ];
        assert_eq!(
            refused_field(
                400,
                r#"{"error":{"message":"Unrecognized request argument supplied: reasoning_effort"}}"#,
                &sent
            ),
            Some("reasoning_effort")
        );
        assert_eq!(
            refused_field(
                400,
                "Unsupported parameter: 'temperature' is not supported with this model.",
                &sent
            ),
            Some("temperature")
        );
        assert_eq!(
            refused_field(422, "extra fields not permitted: stream_options", &sent),
            Some("stream_options")
        );
        assert_eq!(
            refused_field(400, "Unsupported value: max_completion_tokens", &sent),
            Some("max_completion_tokens")
        );
        // Not a refusal, another status, or a field the Engine did not send
        assert_eq!(
            refused_field(400, "temperature must be at most 2", &sent),
            None
        );
        assert_eq!(
            refused_field(500, "unknown field reasoning_effort", &sent),
            None
        );
        assert_eq!(refused_field(400, "unknown field logit_bias", &sent), None);
    }

    #[test]
    fn a_model_that_cannot_stop_thinking_is_known() {
        let openrouter = r#"{"error":{"message":"Reasoning is mandatory for this endpoint and cannot be disabled.","code":400}}"#;
        assert!(thinking_required(400, openrouter));
        assert!(thinking_required(422, "thinking cannot be turned off for this model"));
        // Another status, or a refusal about something else
        assert!(!thinking_required(500, openrouter));
        assert!(!thinking_required(400, "temperature is required"));
        assert!(!thinking_required(400, "reasoning_effort must be one of low, medium, high"));
    }
}
