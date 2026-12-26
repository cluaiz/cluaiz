//! The generated tokens as text for the caller: UTF-8 pieces, the thinking block tracked over tags that
//! may span tokens, the answer read through llama.cpp's parser when there is one (calls held back and
//! sent in the Engine's form at the end), request `stop` strings, and hidden thinking.

use crate::ffi::llama_cpp;
use std::os::raw::c_char;
use tracing::info;

/// Where the thinking block stands
#[derive(Default)]
pub(super) struct Thinking {
    pub in_block: bool,
    /// Thinking tokens generated
    pub tokens: usize,
    /// Any thinking happened in this answer
    pub thought: bool,
    /// The last thinking token ended a line (set per token)
    pub line_end: bool,
}

/// What decides how text goes out (fixed for one answer)
pub(super) struct Rules<'a> {
    pub think_start_tag: &'a str,
    pub think_end_tag: &'a str,
    /// Other tags that end thinking: the parser reads what starts with them as the answer (a tool call)
    pub also_ends: &'a [String],
    pub suppress_thinking: bool,
    pub native_parser: Option<&'a crate::ffi::chat::ChatParser>,
    pub native_tools: bool,
    pub additional_stops: &'a [String],
    pub req_stops: &'a [String],
    pub template_strict: bool,
    pub grammar_lazy: bool,
}

/// After a token: go on, or end the answer with this stop reason
pub(super) enum Flow {
    Go,
    Stop(&'static str),
}

/// The text side of one answer
#[derive(Default)]
pub(super) struct Output {
    utf8_buffer: Vec<u8>,
    /// Everything generated (thinking included), for the parser
    pub generated: String,
    /// The token of each piece of `generated` (llama.cpp's parser reads special tokens by id)
    spans: crate::ffi::chat::TokenSpans,
    /// The answer part, as written
    answer_raw: String,
    /// Answer text held back while it could be the start of a request `stop` string
    stop_hold: String,
    content_stream: cluaiz_core::tool_calls::ContentStream,
    /// Recent output text: a tag can arrive split over several tokens (Gemma 4: "<|channel>" + "thought")
    tag_window: String,
    tag_window_len: usize,
    /// Thinking text held back while it could be the start of a tag that opens a call
    think_hold: String,
    /// The parser sees a tool call: a thinking tag in its arguments is their text
    in_call: bool,
}

impl Output {
    pub fn new(rules: &Rules) -> Self {
        let ends = rules.also_ends.iter().map(String::len).max().unwrap_or(0);
        Self { tag_window_len: rules.think_start_tag.len().max(rules.think_end_tag.len()).max(ends), ..Default::default() }
    }

    /// One accepted token. `set_grammar(active, replay)` wakes or puts to sleep the grammar.
    ///
    /// # Safety
    /// `vocab` is the loaded model's vocabulary.
    pub unsafe fn push_token(
        &mut self,
        vocab: *const std::ffi::c_void,
        token: i32,
        think: &mut Thinking,
        rules: &Rules,
        set_grammar: &mut dyn FnMut(bool, &str),
        callback: &mut dyn FnMut(String) -> bool,
    ) -> Flow {
        // Convert token to UTF-8 piece (special = true ensures reasoning control tokens like <think> and <|channel> are emitted)
        let mut buf = [0u8; 256];
        let n_bytes = llama_cpp::llama_token_to_piece(vocab, token, buf.as_mut_ptr() as *mut c_char, buf.len() as i32, 0, true);
        if n_bytes <= 0 {
            return Flow::Go;
        }
        self.utf8_buffer.extend_from_slice(&buf[..n_bytes as usize]);
        self.spans.push(token, n_bytes as usize);
        let mut piece = String::new();
        match std::str::from_utf8(&self.utf8_buffer) {
            Ok(s) => {
                piece = s.to_string();
                self.utf8_buffer.clear();
            }
            Err(e) => {
                let valid_len = e.valid_up_to();
                if valid_len > 0 {
                    piece = String::from_utf8_lossy(&self.utf8_buffer[..valid_len]).to_string();
                    self.utf8_buffer.drain(..valid_len);
                }
                if let Some(error_len) = e.error_len() {
                    self.utf8_buffer.drain(..error_len);
                }
            }
        }
        if piece.is_empty() {
            return Flow::Go;
        }
        let emit_str = piece.as_str();
        let was_thinking = think.in_block;
        let (think_start_tag, think_end_tag) = (rules.think_start_tag, rules.think_end_tag);

        // Dynamic thinking tag state tracking over the recent text (tags may span tokens)
        self.tag_window.push_str(emit_str);
        if !think_start_tag.is_empty() && !self.in_call && self.tag_window.contains(think_start_tag) {
            think.in_block = true;
            self.tag_window.clear();
        }
        if !think_end_tag.is_empty() && self.tag_window.contains(think_end_tag) {
            think.in_block = false;
            self.tag_window.clear();
        }
        // Thinking also ends where the model opens a tool call inside it (Qwen3.5: `<tool_call>` without
        // `</think>` before it). (the tag, the text from it on)
        let mut call_opened = None;
        if think.in_block {
            let first = rules.also_ends.iter().filter_map(|tag| self.tag_window.find(tag.as_str()).map(|at| (at, tag))).min_by_key(|(at, _)| *at);
            if let Some((at, tag)) = first {
                let opened = self.tag_window[at..].to_string();
                call_opened = Some((tag.as_str(), opened));
                info!("🧠 [NativeStream] The model wrote {tag:?} inside its thinking; thinking ends there");
                think.in_block = false;
                self.tag_window.clear();
            }
        }
        if self.tag_window.len() > self.tag_window_len {
            let mut cut = self.tag_window.len() - self.tag_window_len;
            while !self.tag_window.is_char_boundary(cut) {
                cut += 1;
            }
            self.tag_window.drain(..cut);
        }

        think.line_end = think.in_block && emit_str.contains('\n');

        // Thinking just ended: the grammar wakes up and sees the end tag (llama-server)
        // (a strict grammar starts at the answer itself: nothing to replay)
        if !rules.template_strict {
            let ended_by = call_opened.as_ref().map_or(think_end_tag, |(tag, _)| *tag);
            set_grammar(!think.in_block, if rules.grammar_lazy { ended_by } else { "" });
        }
        self.generated.push_str(emit_str);
        if let Some((_, opened)) = call_opened {
            // The reader of the stream knows only the end tag: it gets that one. The call goes the way of
            // every call: read by the parser, sent when it is whole
            self.answer_raw.push_str(&opened);
            let text = std::mem::take(&mut self.think_hold) + emit_str;
            let shown = if rules.suppress_thinking { "" } else { text.strip_suffix(opened.as_str()).unwrap_or("") };
            return if callback(format!("{shown}{think_end_tag}")) { Flow::Go } else { Flow::Stop("cancel") };
        }
        // A start tag over several tokens (Gemma 4: "<|channel>" + "thought"): its first tokens went to
        // the answer parser, which sends nothing of them. The reader of the stream needs the whole tag,
        // or the thinking looks like the answer.
        let mut opened = None;
        if think.in_block && !was_thinking && rules.native_parser.is_some() {
            let held = (1..think_start_tag.len())
                .rev()
                .filter(|n| think_start_tag.is_char_boundary(*n))
                .find(|n| self.answer_raw.ends_with(&think_start_tag[..*n]))
                .unwrap_or(0);
            self.answer_raw.truncate(self.answer_raw.len() - held);
            let after = emit_str.strip_prefix(&think_start_tag[held..]).unwrap_or("");
            opened = Some(format!("{think_start_tag}{after}"));
        }
        if let Some(parser) = rules.native_parser.filter(|_| !think.in_block && !was_thinking) {
            // The answer goes out as llama.cpp's parser reads it: text only, the call markup is held
            // back and sent in the Engine's form when generation ends
            self.answer_raw.push_str(emit_str);
            if let Some(stop) = rules.additional_stops.iter().find(|stop| self.answer_raw.contains(stop.as_str())) {
                let cut = self.generated.len() - (self.answer_raw.len() - self.answer_raw.find(stop.as_str()).unwrap_or(self.answer_raw.len()));
                self.generated.truncate(cut);
                self.spans.truncate(cut);
                return Flow::Stop("stop");
            }
            let parsed = parser.parse(&self.generated, &self.spans, true).ok();
            // The call being written is not sent yet: a terminal shows it as progress
            if let Some(call) = parsed.as_ref().and_then(|p| p["tool_calls"].as_array()).and_then(|calls| calls.last()) {
                self.in_call = true;
                cluaiz_core::live::set_call(call["name"].as_str().unwrap_or_default(), call["arguments"].as_str().unwrap_or_default());
            }
            if let Some(delta) = parsed.as_ref().and_then(|p| p["content"].as_str()).and_then(|c| {
                self.content_stream.delta(if rules.native_tools { cluaiz_core::tool_calls::before_bare_call(c) } else { c })
            }) {
                if !callback(delta) {
                    return Flow::Stop("cancel");
                }
            }
        } else if think.in_block && rules.suppress_thinking {
            // hidden thinking: not sent, still counted
        } else if !emit_str.is_empty() {
            tracing::debug!("📤 [NativeStream] Emitting token_id {}: {:?}", token, emit_str);
            let mut text = std::mem::take(&mut self.think_hold) + opened.as_deref().unwrap_or(emit_str);
            if think.in_block {
                self.think_hold = text.split_off(text.len() - held_back(&text, rules.also_ends));
                if text.is_empty() {
                    return Flow::Go;
                }
            }
            if !rules.req_stops.is_empty() && !think.in_block && !was_thinking {
                // Request `stop` strings: send nothing that could begin one; at a match send the text
                // before it and end the answer (finish_reason "stop")
                self.stop_hold.push_str(&text);
                match stop_match(&self.stop_hold, rules.req_stops) {
                    StopScan::Found(at) => {
                        if at > 0 && !callback(self.stop_hold[..at].to_string()) {
                            return Flow::Stop("cancel");
                        }
                        self.stop_hold.clear();
                        return Flow::Stop("stop");
                    }
                    StopScan::Send(upto) => {
                        if upto > 0 {
                            let out: String = self.stop_hold.drain(..upto).collect();
                            if !callback(out) {
                                return Flow::Stop("cancel");
                            }
                        }
                    }
                }
            } else if !callback(text) {
                return Flow::Stop("cancel");
            }
        }
        Flow::Go
    }

    /// The end of the answer: text held for a `stop` string that never came, then with native tool calls
    /// the rest of the answer and each call as a <tool_call> block. `stop` is the report's stop reason.
    pub fn finish(&mut self, stop: &str, rules: &Rules, callback: &mut dyn FnMut(String) -> bool) {
        // Thinking held for a call that never came
        if !self.think_hold.is_empty() && stop != "cancel" {
            callback(std::mem::take(&mut self.think_hold));
        }
        // Text held for a `stop` string that never came is part of the answer
        if !self.stop_hold.is_empty() && stop != "stop" && stop != "cancel" {
            callback(std::mem::take(&mut self.stop_hold));
        }
        let Some(parser) = rules.native_parser else { return };
        if stop == "cancel" {
            return;
        }
        match parser.parse(&self.generated, &self.spans, false) {
            Ok(parsed) => {
                let content = parsed["content"].as_str().unwrap_or_default();
                let mut calls = parsed["tool_calls"].as_array().cloned().unwrap_or_default();
                // Stopped by max_tokens or a full context: llama.cpp's final parse is lenient, so a call
                // cut in the middle comes back with half its arguments (2026-11-24: `write_file` ran
                // with a cut payload). llama-server returns such calls with finish_reason "length" and
                // runs nothing (`server-task.cpp`, `to_json_oaicompat_chat`); here a block sent on is
                // run, so none is sent and the answer is the text before the call
                let limited = stop == "limit";
                if limited && !calls.is_empty() {
                    tracing::warn!("🧰 [NativeTools] {} call(s) cut by the token limit: not sent, nothing runs", calls.len());
                    calls.clear();
                }
                let bare = (!limited && calls.is_empty() && rules.native_tools).then(|| cluaiz_core::tool_calls::call_without_open(content)).flatten();
                let text = bare.as_ref().map_or(content, |(before, _, _)| before.as_str());
                if let Some(delta) = self.content_stream.delta(text) {
                    let _ = callback(delta);
                }
                if let Some((_, name, arguments)) = &bare {
                    info!("🧰 [NativeTools] A call without its opening tag: {name}");
                    let _ = callback(format!("\n{}", cluaiz_core::tool_calls::canonical_call(name, arguments)));
                }
                for call in &calls {
                    let name = call["name"].as_str().unwrap_or_default();
                    let block = cluaiz_core::tool_calls::canonical_call(name, call["arguments"].as_str().unwrap_or("{}"));
                    let _ = callback(format!("\n{block}"));
                }
                info!("🧰 [NativeTools] Parsed {} call(s): {:?}", calls.len(), calls.iter().filter_map(|c| c["name"].as_str()).collect::<Vec<_>>());
            }
            Err(e) => {
                // Not readable in the model's format: send what was held back as it was
                tracing::warn!("⚠️ [NativeTools] Output not parsed ({}); sent as written", e);
                if let Some(rest) = self.answer_raw.strip_prefix(self.content_stream.sent()) {
                    let _ = callback(rest.to_string());
                } else if self.content_stream.sent().is_empty() {
                    let _ = callback(self.answer_raw.clone());
                }
            }
        }
    }
}

/// Where a request `stop` string stands in the held answer text
#[derive(Debug, PartialEq)]
enum StopScan {
    /// A stop string starts at this byte: the answer ends before it
    Found(usize),
    /// No stop string yet: the first this many bytes can be sent; the rest could begin one
    Send(usize),
}

fn stop_match(held: &str, stops: &[String]) -> StopScan {
    if let Some(at) = stops.iter().filter_map(|stop| held.find(stop.as_str())).min() {
        return StopScan::Found(at);
    }
    StopScan::Send(held.len() - held_back(held, stops))
}

/// Bytes at the end of `text` that could begin one of `tags` (the longest such end)
fn held_back(text: &str, tags: &[String]) -> usize {
    tags.iter()
        .flat_map(|tag| (1..tag.len()).filter(|n| tag.is_char_boundary(*n)).map(move |n| &tag[..n]))
        .filter(|prefix| text.ends_with(prefix))
        .map(str::len)
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod stop_tests {
    use super::{stop_match, StopScan};

    fn stops(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn stop_strings_end_the_answer_before_them() {
        assert_eq!(stop_match("1\n2\n3\n4\n5", &stops(&["5"])), StopScan::Found(8));
        assert_eq!(stop_match("abc", &stops(&["x"])), StopScan::Send(3));
        // "EN" could begin "END": held back
        assert_eq!(stop_match("the EN", &stops(&["END"])), StopScan::Send(4));
        assert_eq!(stop_match("the END here", &stops(&["END", "the"])), StopScan::Found(0));
        // multi-byte text is cut only at character boundaries
        assert_eq!(stop_match("नमस्", &stops(&["स्ते"])), StopScan::Send("नम".len()));
    }
}
