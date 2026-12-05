//! What shapes the answer: llama.cpp's lazy grammar for the model's tool-call format (asleep while it
//! thinks) and its parser, a strict template grammar (a JSON schema, `tool_choice: required`), or the
//! request's own grammar or JSON schema; the stop strings; and the sampler chain built over them.

use super::request::Request;
use crate::native::core::NativeLlama;
use cluaiz_models::types::StructuralDNA;
use tracing::info;

/// A llama.cpp sampler freed once
pub(super) struct SafeSampler {
    pub sampler: *mut std::ffi::c_void,
}

impl Drop for SafeSampler {
    fn drop(&mut self) {
        if !self.sampler.is_null() {
            unsafe {
                crate::ffi::llama_cpp::llama_sampler_free(self.sampler);
            }
        }
    }
}

/// What the template render decided about tools and the answer
pub(super) struct Shape<'a> {
    pub native_apply: Option<serde_json::Value>,
    pub native_tools: bool,
    pub parse_tools: bool,
    pub parse_answer: bool,
    pub tools_callable: bool,
    pub template_schema: bool,
    pub tool_choice: Option<&'a str>,
}

/// The answer's constraints and the sampler chain of one generation
pub(super) struct Constraints {
    /// llama.cpp's parser for the model's answer format (calls, channels)
    pub native_parser: Option<crate::ffi::chat::ChatParser>,
    /// The grammar sampler (lazy tool-call grammar, strict template grammar or the request's own)
    pub tool_grammar: *mut std::ffi::c_void,
    /// A strict grammar from the template applies from the first token, thinking included
    pub template_strict: bool,
    pub grammar_lazy: bool,
    /// The request's own grammar, checked per picked token (null when the grammar is in the chain)
    pub checked_grammar: *mut std::ffi::c_void,
    /// Strings that end the answer (the template's and the request's `stop`)
    pub additional_stops: Vec<String>,
    /// The sampler chain (it owns a lazy grammar); dropped before `_grammar_owner`, as the locals were
    pub sampler: SafeSampler,
    /// Frees `checked_grammar`
    _grammar_owner: SafeSampler,
}

impl Constraints {
    /// # Safety
    /// `llama` holds a loaded model; `vocab` is its vocabulary.
    pub unsafe fn build(
        llama: &mut NativeLlama,
        dna: &StructuralDNA,
        vocab: *const std::ffi::c_void,
        request: &Request,
        shape: Shape,
        prompt_tokens: &[i32],
    ) -> anyhow::Result<Self> {
        let n_vocab = crate::ffi::llama_cpp::llama_vocab_n_tokens(vocab);
        let req_output = &request.output;
        let Shape { native_apply, native_tools, parse_tools, parse_answer, tools_callable, template_schema, tool_choice } = shape;
        let native_parser = native_apply.as_ref().filter(|_| parse_tools || parse_answer).and_then(|apply| {
            let tools = llama.chat_tools(dna.chat_template.as_deref())?;
            crate::ffi::chat::ChatParser::new(tools, apply)
                .map_err(|e| tracing::warn!("⚠️ [NativeTools] {}; calls are read as <tool_call> blocks only", e))
                .ok()
        });
        // Opt-in (CLUAIZ_JSON_TOOLS_GRAMMAR=on), not yet measured: response_format with callable tools
        // as "a tool call OR JSON matching the schema" (OpenAI), one strict grammar joined from
        // llama.cpp's two (`ffi::chat::json_or_call_spec`). Off: the answer is not constrained, as the
        // owner decided on 2026-11-25 (`tools_callable` in `mod.rs`)
        let json_or_call_on = std::env::var("CLUAIZ_JSON_TOOLS_GRAMMAR").is_ok_and(|v| v == "on" || v == "1");
        let mut json_or_call = match (&native_apply, &native_parser, req_output) {
            (Some(apply), Some(_), Some(cluaiz_core::OutputConstraint::JsonSchema(schema))) if tools_callable && json_or_call_on => {
                llama.chat_tools(dna.chat_template.as_deref()).and_then(|tools| {
                    crate::ffi::chat::json_or_call_spec(tools, apply, schema)
                        .map_err(|e| tracing::warn!("⚠️ [NativeStream] No call-or-JSON grammar ({}); the answer is not constrained", e))
                        .ok()
                })
            }
            _ => None,
        };
        let mut tool_grammar = match (&native_apply, &native_parser) {
            (Some(apply), Some(_)) => {
                let joined = json_or_call.as_ref().map_or(std::ptr::null_mut(), |spec| crate::ffi::chat::tool_grammar(vocab, spec));
                if json_or_call.is_some() && joined.is_null() {
                    tracing::warn!("⚠️ [NativeStream] llama.cpp could not parse the call-or-JSON grammar; the answer is not constrained");
                    json_or_call = None;
                }
                if joined.is_null() { crate::ffi::chat::tool_grammar(vocab, apply) } else { joined }
            }
            _ => std::ptr::null_mut(),
        };
        // A strict grammar from the template: the answer's JSON schema, or tool_choice "required", or
        // the call-or-JSON grammar. Like llama.cpp's common_sampler it applies from the first token,
        // thinking included (the grammar has the thinking block in it), and starts after the generation
        // prompt (`cluaiz_tool_grammar_init` feeds it those tokens)
        let template_strict = !tool_grammar.is_null()
            && (json_or_call.is_some() || native_apply.as_ref().is_some_and(|apply| apply["grammar_lazy"].as_bool() == Some(false)));
        let mut grammar_lazy = !template_strict;
        if json_or_call.is_some() {
            info!("📐 [NativeStream] JSON schema with callable tools: the answer is a tool call or the schema's JSON, one grammar (CLUAIZ_JSON_TOOLS_GRAMMAR)");
        } else if template_strict && template_schema {
            if native_tools {
                info!("📐 [NativeStream] Answer constrained by a JSON schema grammar, in one grammar with the tool calls (llama.cpp)");
            } else {
                info!("📐 [NativeStream] Answer constrained by a JSON schema grammar from the template, thinking block included (llama.cpp)");
            }
        } else if tools_callable && !tool_grammar.is_null() && matches!(req_output, Some(cluaiz_core::OutputConstraint::JsonSchema(_))) {
            info!("📐 [NativeStream] JSON schema with callable tools: the answer is not constrained, so calls stay possible");
        } else if !tool_grammar.is_null() && req_output.is_some() {
            tracing::warn!("⚠️ [NativeStream] This template's tool-call grammar did not take the request's grammar or JSON schema; the answer is not constrained");
        }
        if template_strict && tool_choice == Some("required") {
            info!("🧰 [NativeTools] tool_choice required: the answer must be a call");
        }
        if tool_choice == Some("required") && native_tools && native_apply.is_none() {
            tracing::warn!("⚠️ [NativeTools] tool_choice required is not enforced: the template does not render tools natively");
        }
        // Without a tool grammar, the request's own grammar or JSON schema shapes the answer
        // (llama-server's `grammar` / `response_format`); it too waits until thinking is done
        if tool_grammar.is_null() {
            let gbnf = match req_output {
                Some(cluaiz_core::OutputConstraint::Gbnf(g)) => Some(g.clone()),
                Some(cluaiz_core::OutputConstraint::JsonSchema(schema)) => crate::ffi::chat::json_schema_grammar(schema)
                    .map_err(|e| tracing::warn!("⚠️ [NativeStream] JSON schema not supported ({}); answer not constrained", e))
                    .ok(),
                None => None,
            };
            if let Some(gbnf) = gbnf {
                let spec = serde_json::json!({ "grammar": gbnf, "grammar_lazy": false, "triggers": [] });
                tool_grammar = crate::ffi::chat::tool_grammar(vocab, &spec);
                grammar_lazy = false;
                if tool_grammar.is_null() {
                    tracing::warn!("⚠️ [NativeStream] llama.cpp could not parse the grammar; answer not constrained");
                } else {
                    info!("📐 [NativeStream] Answer constrained by a {} grammar", if matches!(req_output, Some(cluaiz_core::OutputConstraint::Gbnf(_))) { "GBNF" } else { "JSON schema" });
                }
            }
        }
        let mut additional_stops: Vec<String> = native_apply
            .as_ref()
            .and_then(|apply| apply["additional_stops"].as_array())
            .map(|stops| stops.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        additional_stops.extend(request.stops.iter().cloned());
        if let Some(apply) = &native_apply {
            info!(
                "🧰 [NativeTools] Format {} | grammar {} (lazy {}, {} triggers)",
                apply["format"].as_str().unwrap_or("?"),
                if tool_grammar.is_null() { "none" } else { "on" },
                apply["grammar_lazy"].as_bool().unwrap_or(false),
                apply["triggers"].as_array().map_or(0, Vec::len)
            );
        }
        // The request's own grammar (a card, `grammar`, `response_format`) stays out of the chain:
        // `sample_token` checks only the picked token against it (llama.cpp's common_sampler), and this
        // guard frees it. A tool-call grammar stays first in the chain, which owns it, as before (the
        // per-token check was not measured on tool calls).
        let checked_grammar = if grammar_lazy { std::ptr::null_mut() } else { tool_grammar };
        let grammar_owner = SafeSampler { sampler: checked_grammar };
        let chain = crate::native::sampler::build_sampler_chain(
            dna,
            prompt_tokens,
            request.samplers.as_ref(),
            &request.logit_bias,
            n_vocab,
            if grammar_lazy { tool_grammar } else { std::ptr::null_mut() },
        )?;
        Ok(Self {
            native_parser,
            tool_grammar,
            template_strict,
            grammar_lazy,
            checked_grammar,
            additional_stops,
            sampler: SafeSampler { sampler: chain },
            _grammar_owner: grammar_owner,
        })
    }
}
