use serde_json::Value;

/// Parsed representation of an LLM tool call extracted from text/stream accumulator
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedToolCall {
    pub raw_json: String,
    pub raw_fn_name: String,
    pub payload_str: String,
}

/// Robust extraction of `<tool_call>` fragments from a token stream or completed turn.
/// Handles markdown fences, nested JSON objects, and malformed key fallback searches.
pub fn extract_tool_call(text: &str) -> Option<ExtractedToolCall> {
    let start_tag = "<tool_call>";
    let end_tag = "</tool_call>";

    if !text.contains(start_tag) || !text.contains(end_tag) {
        return None;
    }

    // The first block that is a whole call: a provider's answer brings all its calls at once, and
    // the first carries what the provider wants back (Gemini signs only the first of parallel
    // calls). Without one, the last block, read leniently below.
    let first_call = text.match_indices(start_tag).map(|(at, _)| at).find(|&at| {
        let after = &text[at + start_tag.len()..];
        after.find(end_tag).is_some_and(|end| {
            serde_json::from_str::<Value>(after[..end].trim()).is_ok_and(|call| call.get("name").and_then(Value::as_str).is_some())
        })
    });
    let call_start_idx = match first_call {
        Some(at) => at,
        None => text.rfind(start_tag)?,
    };
    if !text.is_char_boundary(call_start_idx) {
        return None;
    }
    let clean_token = &text[call_start_idx..];

    let start_pos = clean_token.find(start_tag)? + start_tag.len();
    let end_pos = clean_token.find(end_tag)?;

    if start_pos > end_pos || !clean_token.is_char_boundary(start_pos) || !clean_token.is_char_boundary(end_pos) {
        return None;
    }
    let raw_json = clean_token[start_pos..end_pos].trim();

    // Strip markdown fences (e.g. ```json ... ```) if model wrapped tool call
    let mut sanitized_json = raw_json;
    if let Some(stripped) = sanitized_json.strip_prefix("```json") {
        sanitized_json = stripped;
    } else if let Some(stripped) = sanitized_json.strip_prefix("```") {
        sanitized_json = stripped;
    }
    if let Some(stripped) = sanitized_json.strip_suffix("```") {
        sanitized_json = stripped;
    }
    let sanitized_json = sanitized_json.trim();

    let parsed_json: Value = serde_json::from_str(sanitized_json)
        .or_else(|_| serde_json::from_str(raw_json))
        .unwrap_or_else(|_| serde_json::json!({ "raw": raw_json }));

    let mut extracted_name = parsed_json
        .get("name")
        .or_else(|| parsed_json.get("function"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Fallback key search if json parse failed or key was missing
    if extracted_name.is_none() || extracted_name.as_deref() == Some("unknown") {
        for key in &["\"name\":", "\"function\":", "\"tool\":"] {
            if let Some(pos) = raw_json.find(key) {
                let start = pos + key.len();
                if raw_json.is_char_boundary(start) {
                    let after = raw_json[start..].trim_start();
                    if let Some(stripped) = after.strip_prefix('"') {
                        if let Some(end_quote) = stripped.find('"') {
                            if stripped.is_char_boundary(end_quote) {
                                extracted_name = Some(stripped[..end_quote].to_string());
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    let raw_fn_name = extracted_name.unwrap_or_else(|| "unknown".to_string());

    let args_val = parsed_json
        .get("arguments")
        .or_else(|| parsed_json.get("parameters"))
        .cloned()
        .unwrap_or(Value::Null);

    let payload_str = if args_val.is_string() {
        args_val.as_str().unwrap().to_string()
    } else if !args_val.is_null() {
        serde_json::to_string(&args_val).unwrap_or_default()
    } else {
        serde_json::to_string(&parsed_json).unwrap_or_default()
    };

    Some(ExtractedToolCall {
        raw_json: raw_json.to_string(),
        raw_fn_name,
        payload_str,
    })
}

/// Every whole `<tool_call>` block in order (OpenAI `parallel_tool_calls`), each read as
/// `extract_tool_call` reads one
pub fn extract_tool_calls(text: &str) -> Vec<ExtractedToolCall> {
    const OPEN: &str = "<tool_call>";
    const CLOSE: &str = "</tool_call>";
    let mut calls = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(OPEN) {
        let block = &rest[at..];
        let Some(end) = block.find(CLOSE).map(|end| end + CLOSE.len()) else { break };
        calls.extend(extract_tool_call(&block[..end]));
        rest = &block[end..];
    }
    calls
}

/// Holds back streamed answer text that is, or may become, a `<tool_call>` block, so the call
/// markup reaches the client as a parsed `tool_calls` delta rather than as answer text
/// (llama-server streams parsed calls the same way).
#[derive(Debug, Default)]
pub struct ToolCallTextGuard {
    held: String,
}

impl ToolCallTextGuard {
    const START_TAG: &'static str = "<tool_call>";

    /// Adds streamed content and returns the part that is safe to show now.
    pub fn push(&mut self, content: &str) -> Option<String> {
        self.held.push_str(content);
        let emit_len = match self.held.find(Self::START_TAG) {
            // A call has started: everything from its tag waits for the parser.
            Some(start) => start,
            // Keep a trailing fragment that could still grow into the tag. The tag is ASCII,
            // so a matching suffix always starts on a character boundary.
            None => {
                let partial = (1..Self::START_TAG.len())
                    .rev()
                    .find(|&n| self.held.ends_with(&Self::START_TAG[..n]))
                    .unwrap_or(0);
                self.held.len() - partial
            }
        };
        let emitted: String = self.held.drain(..emit_len).collect();
        (!emitted.is_empty()).then_some(emitted)
    }

    /// Drops the held markup of a tool call that was parsed and executed.
    pub fn clear(&mut self) {
        self.held.clear();
    }

    /// Text still held when generation ends, e.g. a `<tool_call>` that never closed.
    pub fn flush(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.held);
        (!rest.is_empty()).then_some(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_whole_block_is_read_in_order() {
        let text = "Checking.
<tool_call>{\"name\":\"get_weather\",\"arguments\":{\"city\":\"Paris\"}}</tool_call>
<tool_call>{\"name\":\"get_weather\",\"arguments\":{\"city\":\"Tokyo\"}}</tool_call>
<tool_call>{\"name\":";
        let calls = extract_tool_calls(text);
        assert_eq!(calls.len(), 2, "the unfinished third block is not a call");
        assert_eq!((calls[0].payload_str.as_str(), calls[1].payload_str.as_str()), ("{\"city\":\"Paris\"}", "{\"city\":\"Tokyo\"}"));
    }

    #[test]
    fn test_guard_hides_tool_call_markup() {
        let mut guard = ToolCallTextGuard::default();
        let mut shown = String::new();
        for piece in ["I will read it.", "\n<tool", "_call>\n{\"name\": \"read\"", "}\n</tool_call>"] {
            if let Some(text) = guard.push(piece) {
                shown.push_str(&text);
            }
        }
        guard.clear();
        assert_eq!(shown, "I will read it.\n");
        assert_eq!(guard.flush(), None);
    }

    #[test]
    fn test_guard_releases_text_that_is_not_a_call() {
        let mut guard = ToolCallTextGuard::default();
        assert_eq!(guard.push("a < b and <tool"), Some("a < b and ".to_string()));
        assert_eq!(guard.push("s>"), Some("<tools>".to_string()));
        assert_eq!(guard.push("<tool_call> unfinished"), None);
        assert_eq!(guard.flush(), Some("<tool_call> unfinished".to_string()));
    }

    #[test]
    fn test_extract_clean_tool_call() {
        let input = "I will check the weather.\n<tool_call>{\"name\": \"get_weather\", \"arguments\": {\"city\": \"London\"}}</tool_call>";
        let call = extract_tool_call(input).expect("Should extract tool call");
        assert_eq!(call.raw_fn_name, "get_weather");
        assert!(call.payload_str.contains("London"));
    }

    #[test]
    fn an_object_in_the_arguments_stays_one_with_its_quotes() {
        let given = serde_json::json!({"flow":{"name":"a","steps":[{"id":"w","call":"fs.write","with":{"text":"say \"hi\"\n</b> {{x}}"}}]}});
        let block = cluaiz_core::tool_calls::canonical_call("draft_automation", &given.to_string());
        let call = extract_tool_call(&block).unwrap();
        assert_eq!(call.raw_fn_name, "draft_automation");
        assert_eq!(serde_json::from_str::<Value>(&call.payload_str).unwrap(), given);
    }

    #[test]
    fn test_extract_markdown_fenced_tool_call() {
        let input = "<tool_call>\n```json\n{\"name\": \"search\", \"arguments\": \"rust lang\"}\n```\n</tool_call>";
        let call = extract_tool_call(input).expect("Should extract fenced tool call");
        assert_eq!(call.raw_fn_name, "search");
        assert_eq!(call.payload_str, "rust lang");
    }

    #[test]
    fn the_first_of_several_calls_is_taken_with_what_its_provider_sent() {
        let first = cluaiz_core::tool_calls::canonical_call_with("a", "{}", Some(&serde_json::json!({ "provider": "gemini", "call": { "extra_content": { "google": { "thought_signature": "SIG" } } } })));
        let input = format!("<tool_call>broken</tool_call>\n{first}\n{}", cluaiz_core::tool_calls::canonical_call("b", "{}"));
        let call = extract_tool_call(&input).unwrap();
        assert_eq!(call.raw_fn_name, "a");
        assert!(call.raw_json.contains("SIG"), "the call keeps its provider data: {}", call.raw_json);
    }

    #[test]
    fn test_no_tool_call() {
        let input = "Just standard conversational text with no tags.";
        assert!(extract_tool_call(input).is_none());
    }
}
