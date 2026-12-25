//! Narrow C ABI for native tool calls (`chat_bridge.cpp`): llama.cpp's common chat layer renders
//! tools in the model's own format, gives the lazy tool-call grammar and parses the output.

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::ffi::{c_char, c_void, CStr, CString};

unsafe extern "C" {
    fn cluaiz_chat_templates_init(model: *const c_void, custom_tmpl: *const c_char) -> *mut c_void;
    fn cluaiz_chat_templates_free(tmpls: *mut c_void);
    fn cluaiz_chat_apply(tmpls: *const c_void, request: *const c_char) -> *mut c_char;
    fn cluaiz_chat_parser_init(tmpls: *const c_void, apply: *const c_char) -> *mut c_void;
    fn cluaiz_chat_parser_free(parser: *mut c_void);
    fn cluaiz_chat_parse(parser: *const c_void, text: *const c_char, tokens: *const i32, lens: *const u32, n_spans: usize, partial: bool) -> *mut c_char;
    fn cluaiz_chat_string_free(text: *mut c_char);
    fn cluaiz_json_schema_grammar(schema: *const c_char) -> *mut c_char;
    fn cluaiz_tool_grammar_init(vocab: *const c_void, apply: *const c_char) -> *mut c_void;
    fn cluaiz_tool_grammar_set_active(smpl: *mut c_void, vocab: *const c_void, active: bool, replay: *const c_char);
}

/// Takes a string the bridge allocated and parses it as JSON
unsafe fn take_json(raw: *mut c_char) -> Result<Value> {
    if raw.is_null() {
        bail!("native chat bridge returned nothing");
    }
    // SAFETY: the bridge returns a NUL-terminated malloc'd string, freed right after the copy
    let text = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { cluaiz_chat_string_free(raw) };
    let value: Value = serde_json::from_str(&text)?;
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        bail!("{error}");
    }
    Ok(value)
}

/// The model's templates parsed for tool use (once per loaded model)
pub struct ChatTools(*mut c_void);

// SAFETY: used only by the generation thread that holds the model
unsafe impl Send for ChatTools {}

impl ChatTools {
    pub fn new(model: *const c_void, custom_template: Option<&str>) -> Option<Self> {
        let custom = custom_template.and_then(|t| CString::new(t).ok());
        let ptr = custom.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        // SAFETY: the model outlives this handle (freed before the model)
        let handle = unsafe { cluaiz_chat_templates_init(model, ptr) };
        (!handle.is_null()).then_some(Self(handle))
    }

    /// Renders an OpenAI-style request (`messages`, `tools`, `enable_thinking`,
    /// `chat_template_kwargs`): the prompt and how to constrain and parse the answer
    pub fn apply(&self, request: &Value) -> Result<Value> {
        let request = CString::new(request.to_string())?;
        // SAFETY: live handle; the string lives for the call
        unsafe { take_json(cluaiz_chat_apply(self.0, request.as_ptr())) }
    }
}

impl Drop for ChatTools {
    fn drop(&mut self) {
        // SAFETY: created by cluaiz_chat_templates_init, freed once
        unsafe { cluaiz_chat_templates_free(self.0) }
    }
}

/// Reads the model's output back into content and tool calls (one generation)
pub struct ChatParser(*mut c_void);

/// The tokens of a generated text and the bytes each wrote, in order (`ChatParser::parse`)
#[derive(Debug, Default, Clone)]
pub struct TokenSpans {
    tokens: Vec<i32>,
    lens: Vec<u32>,
}

impl TokenSpans {
    /// The token wrote `bytes` more bytes of the text
    pub fn push(&mut self, token: i32, bytes: usize) {
        if bytes > 0 {
            self.tokens.push(token);
            self.lens.push(bytes as u32);
        }
    }

    /// Keeps only the spans inside the first `len` bytes (the text was cut there)
    pub fn truncate(&mut self, len: usize) {
        let mut at = 0usize;
        let keep = self.lens.iter().take_while(|l| {
            at += **l as usize;
            at <= len
        }).count();
        self.tokens.truncate(keep);
        self.lens.truncate(keep);
    }
}

impl ChatParser {
    /// `apply`: what `tools.apply` returned (the parser is that render's, kept by `tools`)
    pub fn new(tools: &ChatTools, apply: &Value) -> Result<Self> {
        let apply = CString::new(apply.to_string())?;
        // SAFETY: live templates handle; the string lives for the call
        let parser = unsafe { cluaiz_chat_parser_init(tools.0, apply.as_ptr()) };
        if parser.is_null() {
            bail!("native chat parser could not be built");
        }
        Ok(Self(parser))
    }

    /// `text`: everything generated so far, thinking included; `spans`: the token each piece of it
    /// came from and that piece's length in bytes, in order (llama.cpp's parser matches special tokens,
    /// such as a template's tool-call tags, by id). `partial` while generating.
    pub fn parse(&self, text: &str, spans: &TokenSpans, partial: bool) -> Result<Value> {
        let text = CString::new(text).map_err(|_| anyhow!("output holds a NUL byte"))?;
        // SAFETY: live parser; the string and both arrays live for the call
        unsafe { take_json(cluaiz_chat_parse(self.0, text.as_ptr(), spans.tokens.as_ptr(), spans.lens.as_ptr(), spans.tokens.len(), partial)) }
    }
}

impl Drop for ChatParser {
    fn drop(&mut self) {
        // SAFETY: created by cluaiz_chat_parser_init, freed once
        unsafe { cluaiz_chat_parser_free(self.0) }
    }
}

/// The tool-call grammar sampler (owned by the chain it is added to). Null when the request has
/// no grammar or llama.cpp cannot build it.
///
/// # Safety
/// `vocab` is the loaded model's vocabulary.
pub unsafe fn tool_grammar(vocab: *const c_void, apply: &Value) -> *mut c_void {
    let Ok(apply) = CString::new(apply.to_string()) else {
        return std::ptr::null_mut();
    };
    // SAFETY: caller guarantees the vocab; the string lives for the call
    unsafe { cluaiz_tool_grammar_init(vocab, apply.as_ptr()) }
}

/// Switches the grammar on outside thinking (replaying `replay`, the thinking end tag) or off
///
/// # Safety
/// `grammar` is live (its chain is) and used by this generation thread only.
pub unsafe fn set_tool_grammar_active(grammar: *mut c_void, vocab: *const c_void, active: bool, replay: &str) {
    let replay = CString::new(replay).unwrap_or_default();
    // SAFETY: caller guarantees the sampler and vocab
    unsafe { cluaiz_tool_grammar_set_active(grammar, vocab, active, replay.as_ptr()) }
}

/// A JSON schema as a GBNF grammar (llama.cpp's `json_schema_to_grammar`)
pub fn json_schema_grammar(schema: &Value) -> Result<String> {
    let schema = CString::new(schema.to_string())?;
    // SAFETY: the string lives for the call; the result is freed by take_json
    let out = unsafe { take_json(cluaiz_json_schema_grammar(schema.as_ptr())) }?;
    out["grammar"].as_str().map(str::to_string).ok_or_else(|| anyhow!("no grammar"))
}

/// The grammar spec for "a tool call OR JSON matching `schema`" (OpenAI's `response_format` with
/// tools), from `tool_apply`, the render with tools whose lazy grammar and parser the request uses.
/// llama.cpp keeps only the schema when both are given (chat-auto-parser-generator.cpp
/// `build_parser`), so it renders the same request again without tools to get its strict schema
/// grammar (thinking block included), and the tool-call rules join it where the answer starts
/// (`cluaiz_core::grammar::answer_or_tool_call`). Strict: the spec holds the schema render's
/// `generation_prompt`, which `cluaiz_tool_grammar_init` feeds first, as for a template grammar.
pub fn json_or_call_spec(tools: &ChatTools, tool_apply: &Value, schema: &Value) -> Result<Value> {
    if tool_apply["grammar_lazy"].as_bool() != Some(true) {
        bail!("the tool-call grammar is not lazy");
    }
    if !cluaiz_core::grammar::triggers_allow_merge(&tool_apply["triggers"]) {
        bail!("the call format's triggers are not plain tags, so a call and a JSON answer cannot be told apart");
    }
    let tool_gbnf = tool_apply["grammar"].as_str().filter(|g| !g.is_empty()).ok_or_else(|| anyhow!("no tool-call grammar"))?;
    let mut request = tool_apply["request"].clone();
    let fields = request.as_object_mut().ok_or_else(|| anyhow!("the render has no request"))?;
    fields.remove("tools");
    fields.remove("tool_choice");
    fields.insert("json_schema".into(), schema.clone());
    let mut spec = tools.apply(&request)?;
    if spec["grammar_lazy"].as_bool() != Some(false) {
        bail!("the schema render gave no strict grammar");
    }
    if spec["generation_prompt"] != tool_apply["generation_prompt"] {
        bail!("the renders with and without tools end differently");
    }
    let schema_gbnf = spec["grammar"].as_str().filter(|g| !g.is_empty()).ok_or_else(|| anyhow!("no schema grammar"))?;
    let merged = cluaiz_core::grammar::answer_or_tool_call(schema_gbnf, tool_gbnf).map_err(|e| anyhow!(e))?;
    spec["grammar"] = Value::String(merged);
    spec["triggers"] = Value::Array(Vec::new());
    Ok(spec)
}

#[cfg(test)]
mod span_tests {
    use super::TokenSpans;

    #[test]
    fn spans_follow_a_cut_text() {
        let mut spans = TokenSpans::default();
        spans.push(10, 3);
        spans.push(11, 0);
        spans.push(12, 4);
        spans.push(13, 2);
        assert_eq!((spans.tokens.clone(), spans.lens.clone()), (vec![10, 12, 13], vec![3, 4, 2]));
        spans.truncate(8);
        assert_eq!((spans.tokens.clone(), spans.lens.clone()), (vec![10, 12], vec![3, 4]));
        spans.truncate(2);
        assert!(spans.tokens.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The way of a call of an installed model: schema, grammar, text of the model, call of the turn
    #[test]
    fn a_function_with_an_object_argument_gets_a_grammar_and_its_call_keeps_the_object() {
        let template = concat!(env!("CARGO_MANIFEST_DIR"), "/llama.cpp/models/templates/Qwen-Qwen3-0.6B.jinja");
        let template = std::fs::read_to_string(template).unwrap();
        let tools = ChatTools::new(std::ptr::null(), Some(&template)).unwrap();
        let step = json!({"type":"object","properties":{"id":{"type":"string"},"call":{"type":"string"},"with":{}},"additionalProperties":true});
        let flow = json!({"type":"object","required":["name","steps"],"additionalProperties":true,"properties":{
            "name":{"type":"string","pattern":"^[a-z0-9][a-z0-9_-]{0,63}$"},"steps":{"type":"array","items":step}}});
        let request = json!({"messages":[{"role":"user","content":"hi"}],"tools":[{"type":"function","function":{
            "name":"draft_automation","description":"d","parameters":{"type":"object","properties":{"flow":flow}}}}]});
        let applied = tools.apply(&request).unwrap();
        let grammar = applied["grammar"].as_str().unwrap();
        assert!(grammar.contains("call") && grammar.contains("additional"), "{grammar}");
        println!("{grammar}");
        let given = json!({"flow":{"name":"a","steps":[{"id":"w","call":"fs.write","with":{"text":"say \"hi\" {{x}}"}}]}});
        // The grammar writes the name first
        let text = format!("<tool_call>\n{{\"name\": \"draft_automation\", \"arguments\": {given}}}\n</tool_call>");
        let parsed = ChatParser::new(&tools, &applied).unwrap().parse(&text, &TokenSpans::default(), false).unwrap();
        println!("{parsed}");
        let call = &parsed["tool_calls"][0];
        let call = call.get("function").unwrap_or(call);
        let arguments = call["arguments"].as_str().map_or_else(|| call["arguments"].clone(), |a| serde_json::from_str(a).unwrap());
        assert_eq!((call["name"].as_str(), arguments), (Some("draft_automation"), given));
    }
}
