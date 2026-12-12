//! The prompt through the model's chat template. Native tool calls: the template renders the tools and
//! the tool turns in the model's own format, and llama.cpp gives the grammar and parser for its calls
//! (llama-server's path); otherwise the tools go inline in the system message. What llama.cpp
//! returned for the last native render (grammar, triggers, parser) is kept for the sampler.

use crate::native::core::NativeLlama;
use cluaiz_models::types::StructuralDNA;
use std::cell::RefCell;

/// Renders a request's messages, always the same way for one request
pub(super) struct Renderer<'a> {
    pub dna: &'a StructuralDNA,
    pub native_tools: Option<serde_json::Value>,
    pub tool_choice: Option<String>,
    /// OpenAI `parallel_tool_calls`, passed to llama.cpp's template call
    pub parallel_tool_calls: bool,
    /// The answer's JSON schema, passed to the template call (see `template_schema` in `mod.rs`)
    pub template_schema: Option<serde_json::Value>,
    pub enable_thinking: bool,
    pub is_pivot: bool,
    pub think_end_tag: String,
    /// Without tools the answer is read by llama.cpp's parser too
    pub parse_answer: bool,
    /// What llama.cpp returned for the last native render (grammar, triggers, parser)
    pub native_apply: RefCell<Option<serde_json::Value>>,
}

impl Renderer<'_> {
    pub fn render(&self, llama: &NativeLlama, messages: &[(String, String)]) -> anyhow::Result<String> {
        let dna = self.dna;
        let (enable_thinking, is_pivot, think_end_tag) = (self.enable_thinking, self.is_pivot, self.think_end_tag.as_str());
        let native_apply = &self.native_apply;
        if let Some(tools) = &self.native_tools {
            if let Some(chat_tools) = llama.chat_tools(dna.chat_template.as_deref()) {
                let mut request = serde_json::json!({
                    "messages": cluaiz_core::tool_calls::openai_messages(messages),
                    "tools": tools,
                    "enable_thinking": enable_thinking,
                });
                if let Some(choice) = &self.tool_choice {
                    request["tool_choice"] = serde_json::json!(choice);
                }
                if self.parallel_tool_calls {
                    request["parallel_tool_calls"] = serde_json::json!(true);
                }
                if let Some(schema) = &self.template_schema {
                    request["json_schema"] = schema.clone();
                }
                match chat_tools.apply(&request) {
                    Ok(apply) if apply["supports_tools"].as_bool() == Some(false) => {
                        tracing::info!("🧰 [NativeTools] The template does not render tools; they go inline")
                    }
                    Ok(apply) if apply["prompt"].as_str().is_some_and(|p| {
                        // A template that loses a message falls back to the inline form
                        let missing = cluaiz_core::tool_calls::missing_messages(p, messages);
                        if !missing.is_empty() {
                            tracing::warn!("⚠️ [NativeTools] The tool template dropped messages {:?}; tools go inline", missing);
                        }
                        !p.trim().is_empty() && missing.is_empty()
                    }) => {
                        let prompt = apply["prompt"].as_str().unwrap_or_default().to_string();
                        tracing::debug!("🧰 [NativeTools] Rendered prompt:\n{}", prompt);
                        *native_apply.borrow_mut() = Some(apply);
                        return Ok(prompt);
                    }
                    Ok(_) => tracing::warn!("⚠️ [NativeTools] Empty prompt from the tool template; tools go inline"),
                    Err(e) => tracing::warn!("⚠️ [NativeTools] Tool template failed ({}); tools go inline", e),
                }
            }
            // Inline fallback: the schemas in the system message, calls as <tool_call> blocks
            *native_apply.borrow_mut() = None;
            let schemas: Vec<serde_json::Value> = tools.as_array().cloned().unwrap_or_default();
            let block = cluaiz_core::tool_calls::inline_tools(&schemas);
            let mut with_tools = messages.to_vec();
            match with_tools.first_mut() {
                Some((role, content)) if role.eq_ignore_ascii_case("system") => {
                    *content = format!("{content}\n\n{block}");
                }
                _ => with_tools.insert(0, ("system".to_string(), block)),
            }
            return render_inline(llama, dna, &with_tools, enable_thinking, is_pivot, think_end_tag);
        }
        let prompt = render_inline(llama, dna, messages, enable_thinking, is_pivot, think_end_tag)?;
        *native_apply.borrow_mut() = self
            .parse_answer
            .then(|| llama.chat_tools(dna.chat_template.as_deref()))
            .flatten()
            .and_then(|chat_tools| {
                let mut request = serde_json::json!({
                    "messages": cluaiz_core::tool_calls::openai_messages(messages),
                    "enable_thinking": enable_thinking,
                });
                if let Some(schema) = &self.template_schema {
                    request["json_schema"] = schema.clone();
                }
                chat_tools
                    .apply(&request)
                    .or_else(|e| match request.as_object_mut().and_then(|fields| fields.remove("json_schema")) {
                        // A schema llama.cpp cannot turn into a grammar: the parser stays, as before
                        // e654894f, and the schema grammar below says whether it applies
                        Some(_) => {
                            tracing::warn!("📝 [NativeTemplate] The template did not take the JSON schema ({}); answer parser kept without it", e);
                            chat_tools.apply(&request)
                        }
                        None => Err(e),
                    })
                    .map_err(|e| tracing::debug!("📝 [NativeTemplate] No answer parser: {}", e))
                    .ok()
            })
            // Content-only: the answer is the text; a render unlike the prompt: its parser
            // would read another conversation
            .filter(|apply| {
                let same = apply["prompt"].as_str() == Some(prompt.as_str());
                tracing::debug!("📝 [NativeTemplate] Answer parser: format {} | same prompt {}", apply["format"], same);
                apply["format_id"].as_i64().is_some_and(|id| id != 0) && same
            });
        Ok(prompt)
    }
}

/// `render_prompt`, and when the template has no place for the `tool` role (it drops tool results
/// without an error), again with the results as `<tool_response>` user turns
fn render_inline(
    llama: &NativeLlama,
    dna: &StructuralDNA,
    messages: &[(String, String)],
    enable_thinking: bool,
    is_pivot: bool,
    think_end_tag: &str,
) -> anyhow::Result<String> {
    let rendered = render_prompt(llama, dna, messages, enable_thinking, is_pivot, think_end_tag)?;
    let dropped_tool = cluaiz_core::tool_calls::missing_messages(&rendered, messages)
        .into_iter()
        .any(|i| messages[i].0 == "tool");
    if !dropped_tool {
        return Ok(rendered);
    }
    tracing::info!("🧰 [NativeTemplate] The template drops tool results; they go in as <tool_response> user turns");
    let as_user = cluaiz_core::tool_calls::tool_results_as_user(messages);
    render_prompt(llama, dna, &as_user, enable_thinking, is_pivot, think_end_tag)
}

/// `messages` through the model's chat template (llama.cpp's common template engine). A continuation
/// (pivot) first closes an open thinking block.
fn render_prompt(
    llama: &NativeLlama,
    dna: &StructuralDNA,
    messages: &[(String, String)],
    enable_thinking: bool,
    is_pivot: bool,
    think_end_tag: &str,
) -> anyhow::Result<String> {
    let msg_refs: Vec<(&str, &str)> = messages
        .iter()
        .map(|(r, c)| (r.as_str(), c.as_str()))
        .collect();
    match crate::native::templater::apply_chat_template(
        llama.model_ptr,
        llama.chat_templates_for(dna.chat_template.as_deref()),
        dna.chat_template.as_deref(),
        &msg_refs,
        true,
        enable_thinking,
    ) {
        Ok(rendered) if !rendered.trim().is_empty() => {
            if is_pivot && !think_end_tag.is_empty() {
                Ok(format!("\n{}\n{}", think_end_tag, rendered))
            } else {
                Ok(rendered)
            }
        }
        Ok(_) => Err(anyhow::anyhow!(
            "llama_chat_apply_template returned empty prompt"
        )),
        Err(e) => {
            tracing::error!("❌ [NativeTemplate] llama.cpp chat template error: {}", e);
            Err(e)
        }
    }
}
