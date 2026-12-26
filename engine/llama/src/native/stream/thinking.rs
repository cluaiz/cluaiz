//! Thinking for one request: whether the prompt turns it on, whether the caller sees it, the budget
//! ("Effort") as a token limit in the room the prompt leaves, and the text that closes it early.

use super::request::Request;
use crate::native::core::NativeLlama;
use cluaiz_models::types::StructuralDNA;
use tracing::info;

/// What the request and the template decide about thinking
pub(super) struct ThinkPlan {
    /// The template is asked to let the model think
    pub enable: bool,
    /// Thinking stays on in the prompt with a budget of 0 (the template switches it at the very start)
    pub zero_budget: bool,
    /// Thinking is generated but not sent to the caller
    pub suppress: bool,
    pub start_tag: String,
    pub end_tag: String,
    /// Other tags that end thinking in the format the answer is read in: for many models the tag that
    /// opens a tool call (`read_end_tags`)
    pub also_ends: Vec<String>,
}

impl ThinkPlan {
    /// Thinking tags: llama.cpp's template engine read them once at load (NativeLlama::load stores exactly
    /// its result in the DNA, empty when the template has none); no name-based filtering
    pub fn decide(llama: &NativeLlama, dna: &StructuralDNA, request: &Request) -> Self {
        let start_tag = dna.think_tag_schema.clone();
        let end_tag = dna.think_end_schema.clone();
        let mode = request.think_mode();
        let mut enable = !matches!(mode.as_str(), "off" | "false" | "0" | "hide");
        // A job that wants no thinking but the chat's own prompt start (to reuse its KV) sends the turn's
        // think mode and `thinking_off_keeps_prefix`. Thinking is turned off in the prompt, except where
        // the template writes the switch at the very start (Gemma 4 in its system turn): there it stays
        // on with a zero thinking budget.
        let mut zero_budget = false;
        if request.keep_prefix && enable && !start_tag.is_empty() {
            let probe = [("system", "S7xq"), ("user", "U9zk")];
            let templates = llama.chat_templates_for(dna.chat_template.as_deref());
            let on = crate::native::templater::apply_chat_template(llama.model_ptr, templates, dna.chat_template.as_deref(), &probe, true, true);
            let off = crate::native::templater::apply_chat_template(llama.model_ptr, templates, dna.chat_template.as_deref(), &probe, true, false);
            if let (Ok(on), Ok(off)) = (on, off) {
                // The user turn ends the same way in both: compare everything before it
                let before = |p: &str| p.find("U9zk").map(|i| p[..i].to_string()).unwrap_or_default();
                if before(&on) != before(&off) {
                    zero_budget = true;
                    info!("🧠 [NativeStream] Thinking stays on in the prompt (the template switches it at the start); budget 0");
                } else {
                    enable = false;
                }
            }
        }
        let suppress = request.keep_prefix
            || match mode.as_str() {
                "off" | "false" | "0" | "hide" => true,
                "on" | "true" | "1" | "show" => false,
                _ => false, // "auto" lets model natural tags emit
            };
        Self { enable, zero_budget, suppress, start_tag, end_tag, also_ends: Vec::new() }
    }

    /// Takes every tag that ends thinking from the render the answer is read with (llama.cpp's
    /// `thinking_end_tags`): its parser and its tool-call grammar end thinking at each of them, so the
    /// stream and the thinking gate have to as well
    pub fn read_end_tags(&mut self, apply: &serde_json::Value) {
        if self.end_tag.is_empty() {
            return;
        }
        let tags = apply["thinking_end_tags"].as_array().into_iter().flatten().filter_map(|tag| tag.as_str());
        self.also_ends = tags.filter(|tag| !tag.is_empty() && !tag.contains(&self.end_tag)).map(str::to_string).collect();
    }

    /// The model thinks before answering (its room is taken from the answer's)
    pub fn thinks(&self) -> bool {
        self.enable && !self.start_tag.is_empty()
    }

    /// Does the rendered prompt itself end inside an open thinking block (the template wrote the start
    /// tag)? Then the model never prints that tag, so it is sent first and every reader (API stream
    /// filter, non-streaming split) sees the block start where it really is. Decided from the rendered
    /// prompt, not from the template's source, so it holds for any template.
    pub fn prompt_opens(&self, prompt: &str, is_pivot: bool) -> bool {
        let last = |tag: &str| if tag.is_empty() { None } else { prompt.rfind(tag) };
        !is_pivot
            && match (last(&self.start_tag), last(&self.end_tag)) {
                (Some(start), Some(end)) => start > end,
                (Some(_), None) => true,
                _ => false,
            }
    }

    /// What is written to close thinking early: the request's or the settings' budget message, else the
    /// managed `chat.thinking_close` prompt (Qwen's early-stopping text), then the end tag, so the model
    /// answers from what it thought instead of stopping mid-thought
    pub fn close_text(&self, budget_message: Option<&str>) -> String {
        match budget_message {
            Some(message) => format!("{}{}", message, self.end_tag),
            None => format!("\n{}\n{}", cluaiz_core::prompts::text("chat.thinking_close").trim(), self.end_tag),
        }
    }

    /// The thinking budget ("Effort") as tokens: room for thinking = context left after the prompt minus
    /// the answer's reserve, so whatever budget was chosen, the answer still fits; Low/Medium/High are
    /// shares of it (settings), Auto is set by the last measured decode speed, at most High
    pub fn limit(&self, llama: &NativeLlama, request: &Request, room: usize) -> (cluaiz_core::ThinkingBudget, cluaiz_core::ThinkingLimit) {
        let budget = if self.zero_budget { cluaiz_core::ThinkingBudget::Tokens(0) } else { request.reasoning_effort.clone().unwrap_or_default() };
        let presets = cluaiz_core::Settings::current().optimization.thinking_presets;
        let limit = budget.limit(room, &presets, llama.decode_per_second);
        if budget == cluaiz_core::ThinkingBudget::Auto && self.enable {
            match llama.decode_per_second {
                Some(speed) => info!(
                    "🧠 [NativeStream] Auto thinking ceiling {} tokens ({:.1} t/s for up to {:.0} s, room {})",
                    limit.tokens, speed, cluaiz_core::AUTO_THINK_SECONDS, room
                ),
                None => info!("🧠 [NativeStream] Auto thinking ceiling {} tokens (High's share of room {}; no speed measured yet)", limit.tokens, room),
            }
        }
        if limit.capped {
            info!("🧠 [NativeStream] Thinking budget {:?} lowered to {} tokens so the answer fits the context", budget, limit.tokens);
        }
        (budget, limit)
    }
}
