//! Tool calls and thinking together, on llama.cpp's own parts: the vocabulary and the chat template of
//! Qwen3.5 (both in its repository), the grammar, the thinking gate and the parser. No model weights: a
//! script says which token the model wants next, and the samplers decide what comes of it.

use super::decode::close_open_thinking;
use super::output::{Flow, Output, Rules};
use super::sequence::{set_grammar, Sequence};
use super::thinking::ThinkPlan;
use crate::ffi::chat::{tool_grammar, ChatParser, ChatTools};
use crate::ffi::llama_cpp as ffi;
use crate::ffi::reasoning::{ReasoningHandle, ThinkTags};
use crate::native::core::ContextReport;
use crate::native::sampler::sample_logits;
use serde_json::json;
use std::ffi::{c_void, CString};

const CALL: &str = "<tool_call>\n<function=get_weather>\n<parameter=city>\nPune\n</parameter>\n</function>\n</tool_call>";

/// The vocabulary, freed last
struct Vocab(*mut c_void);

impl Drop for Vocab {
    fn drop(&mut self) {
        // SAFETY: loaded by `Vocab::load`, freed once
        unsafe { ffi::llama_model_free(self.0) }
    }
}

impl Vocab {
    fn load() -> Self {
        let path = CString::new(concat!(env!("CARGO_MANIFEST_DIR"), "/llama.cpp/models/ggml-vocab-qwen35.gguf")).unwrap();
        // SAFETY: a file of llama.cpp's repository, vocabulary only
        let model = unsafe {
            let mut params = ffi::llama_model_default_params();
            params.vocab_only = true;
            ffi::llama_model_load_from_file(path.as_ptr(), params)
        };
        assert!(!model.is_null());
        Self(model)
    }

    fn vocab(&self) -> *const c_void {
        // SAFETY: a live model
        unsafe { ffi::llama_model_get_vocab(self.0) }
    }

    fn tokens(&self, text: &str) -> Vec<i32> {
        let mut out = vec![0; text.len() + 8];
        // SAFETY: a live vocabulary; the buffers live for the call
        let n = unsafe { ffi::llama_tokenize(self.vocab(), text.as_ptr().cast(), text.len() as i32, out.as_mut_ptr(), out.len() as i32, false, true) };
        out.truncate(usize::try_from(n).unwrap());
        out
    }
}

/// What came of a script
struct Answer {
    sent: String,
    ended_by: &'static str,
    thinking_tokens: usize,
}

/// The generation loop's order (`decode::generate`) without a model: the prompt has opened the thinking, the
/// model wants the tokens of `script[0]` and then its end; each time its thinking is closed for it, it goes on
/// with the next text. `watch` sees the state after every kept token.
fn answer(script: &[&str], mut watch: impl FnMut(&Sequence)) -> anyhow::Result<Answer> {
    let model = Vocab::load();
    let vocab = model.vocab();
    let template = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/llama.cpp/models/templates/Qwen3.5-4B.jinja"))?;
    let tools = ChatTools::new(model.0, Some(&template)).unwrap();
    let apply = tools.apply(&json!({"messages": [{"role": "user", "content": "Weather in Pune?"}], "tools": [{"type": "function", "function": {
        "name": "get_weather", "description": "d", "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]}))?;
    let parser = ChatParser::new(&tools, &apply)?;
    let mut think = ThinkPlan { enable: true, zero_budget: false, suppress: false, start_tag: "<think>".into(), end_tag: "</think>".into(), also_ends: Vec::new() };
    think.read_end_tags(&apply);
    let rules = Rules {
        think_start_tag: &think.start_tag,
        think_end_tag: &think.end_tag,
        also_ends: &think.also_ends,
        suppress_thinking: false,
        native_parser: Some(&parser),
        native_tools: true,
        additional_stops: &[],
        req_stops: &[],
        template_strict: true,
        grammar_lazy: false,
    };
    // SAFETY: every handle lives until the end of this function and stays on this thread; the chain and the
    // grammar are freed once, before the vocabulary
    unsafe {
        let grammar = tool_grammar(vocab, &apply);
        assert!(!grammar.is_null() && apply["grammar_lazy"] == json!(false));
        let greedy = ffi::llama_sampler_chain_init(ffi::LlamaSamplerChainParams { no_perf: true });
        ffi::llama_sampler_chain_add(greedy, ffi::llama_sampler_init_greedy());
        let close = think.close_text(None);
        let tags = ThinkTags { start: &think.start_tag, end: &think.end_tag, also_ends: &think.also_ends, forced: &close };
        let (chain, gate) = ReasoningHandle::wrap(greedy, vocab, grammar, tags, 500, true)?;
        let mut seq = Sequence::new(Vec::new(), 0, ContextReport::default(), Output::new(&rules));
        set_grammar(&mut seq.grammar_active, grammar, vocab, true, "");
        seq.think.in_block = true;

        let mut sent = String::new();
        let mut callback = |text: String| {
            sent.push_str(&text);
            true
        };
        let end = ffi::llama_vocab_eos(vocab);
        let mut parts = script.iter().map(|text| model.tokens(text));
        let mut wanted = parts.next().unwrap_or_default().into_iter();
        let mut logits = vec![0.0f32; ffi::llama_vocab_n_tokens(vocab) as usize];
        let result = loop {
            // While the gate writes the closing text the model has no say
            let want = if gate.is_forcing() { end } else { wanted.next().unwrap_or(end) };
            logits[want as usize] = 10.0;
            let token = sample_logits(chain, grammar, &logits);
            logits[want as usize] = 0.0;
            let token = match token {
                Ok(token) => token.expect("the chain picks a token"),
                Err(e) => break Err(e),
            };
            if ffi::llama_vocab_is_eog(vocab, token) {
                if close_open_thinking(&mut seq, &rules, &gate) {
                    wanted = parts.next().unwrap_or_default().into_iter();
                    continue;
                }
                break Ok(());
            }
            let Sequence { output, think: state, grammar_active, .. } = &mut seq;
            let mut wake = |active: bool, replay: &str| set_grammar(grammar_active, grammar, vocab, active, replay);
            let flow = output.push_token(vocab, token, state, &rules, &mut wake, &mut callback);
            assert!(matches!(flow, Flow::Go));
            seq.think.tokens += usize::from(seq.think.in_block);
            watch(&seq);
        };
        seq.output.finish("eos", &rules, &mut callback);
        ffi::llama_sampler_free(chain);
        ffi::llama_sampler_free(grammar);
        result.map(|()| Answer { sent, ended_by: seq.ended_by, thinking_tokens: seq.think.tokens })
    }
}

/// How often the call of `get_weather` was sent
fn calls(sent: &str) -> usize {
    sent.matches("\"get_weather\"").count()
}

/// Run 178: the call opened inside the thinking, the model ended, `</think>` was forced into a grammar that
/// was already complete, llama.cpp threw and the server process ended
#[test]
fn a_call_opened_inside_the_thinking_ends_it_and_the_answer() {
    let answer = answer(&[&format!("Pune it is.\n{CALL}")], |_| {}).unwrap();
    assert!(answer.sent.starts_with("Pune it is.\n</think>"), "{}", answer.sent);
    assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{}", answer.sent);
    assert!(answer.sent.contains("Pune\""), "{}", answer.sent);
    assert!(answer.thinking_tokens < 10, "the call is not thinking: {}", answer.thinking_tokens);
}

/// The tag is several tokens in this vocabulary (one in the models'): what only looks like its start is thinking
#[test]
fn thinking_that_looks_like_the_start_of_a_call_is_sent() {
    let answer = answer(&["Is a <tool_box> needed? No. <tool", "\n\nIt is noon."], |_| {}).unwrap();
    assert!(answer.sent.starts_with("Is a <tool_box> needed? No. <tool"), "{}", answer.sent);
    assert_eq!((calls(&answer.sent), answer.ended_by), (0, "closed"));
}

#[test]
fn an_end_inside_the_thinking_is_still_closed_once_and_answered() {
    let answer = answer(&["Noon, I think.", "\n\nIt is noon."], |_| {}).unwrap();
    assert_eq!(answer.ended_by, "closed");
    let (thinking, text) = answer.sent.split_once("</think>").unwrap();
    assert!(thinking.starts_with("Noon, I think."), "{thinking}");
    assert_eq!((text.trim(), calls(text)), ("It is noon.", 0));
}

/// After thinking closed for the model it may call too
#[test]
fn a_call_after_the_closed_thinking_is_read() {
    let answer = answer(&["Noon, I think.", &format!("\n\n{CALL}")], |_| {}).unwrap();
    assert_eq!((calls(&answer.sent), answer.ended_by), (1, "closed"), "{}", answer.sent);
}

/// A thinking tag in an argument is the argument's text: no thinking opens there, so nothing is closed
#[test]
fn a_thinking_tag_in_an_argument_does_not_open_thinking() {
    let call = CALL.replace("Pune", "<think>\nPune");
    let mut seen = 0;
    let answer = answer(&[&format!("Pune.\n</think>\n\n{call}")], |seq| {
        if seq.output.generated.contains("<parameter=city>\n<think>") {
            assert!(!seq.think.in_block);
            seen += 1;
        }
    })
    .unwrap();
    assert!(seen > 5, "{seen}");
    assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{}", answer.sent);
    assert!(answer.sent.contains(r#"{"city":"<think>\nPune"}"#), "{}", answer.sent);
}

/// llama.cpp's exception comes back as an error of the request
#[test]
fn a_token_the_grammar_refuses_is_an_error_and_not_the_end_of_the_process() {
    let model = Vocab::load();
    let vocab = model.vocab();
    let (yes, no) = (model.tokens("yes")[0], model.tokens("no")[0]);
    // SAFETY: as in `answer`
    unsafe {
        let grammar = tool_grammar(vocab, &json!({"grammar": "root ::= \"yes\"", "grammar_lazy": false, "triggers": []}));
        let mut active = false;
        set_grammar(&mut active, grammar, vocab, true, "");
        let e = crate::ffi::sampler::accept(grammar, no).unwrap_err().to_string();
        assert!(e.contains("Unexpected empty grammar stack"), "{e}");
        ffi::llama_sampler_free(grammar);

        // A chain that leaves only a token the grammar refuses
        let grammar = tool_grammar(vocab, &json!({"grammar": "root ::= \"yes\"", "grammar_lazy": false, "triggers": []}));
        active = false;
        set_grammar(&mut active, grammar, vocab, true, "");
        let mut logits = vec![f32::NEG_INFINITY; ffi::llama_vocab_n_tokens(vocab) as usize];
        logits[no as usize] = 1.0;
        let chain = ffi::llama_sampler_chain_init(ffi::LlamaSamplerChainParams { no_perf: true });
        ffi::llama_sampler_chain_add(chain, ffi::llama_sampler_init_greedy());
        let e = sample_logits(chain, grammar, &logits).unwrap_err().to_string();
        assert!(e.contains("no token fits"), "{e}");
        // The grammar has not moved: the token it takes still goes in
        logits[yes as usize] = 0.5;
        assert_eq!(sample_logits(chain, grammar, &logits).unwrap(), Some(yes));
        ffi::llama_sampler_free(chain);
        ffi::llama_sampler_free(grammar);
    }
}
