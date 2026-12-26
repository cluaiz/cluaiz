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

/// A model's answer format: its vocabulary and template in llama.cpp's repository, its thinking tags and a call
struct Format {
    vocab: &'static str,
    template: &'static str,
    start: &'static str,
    end: &'static str,
    /// The prompt itself opens the thinking
    opens: bool,
    call: &'static str,
}

const QWEN: Format = Format { vocab: "qwen35", template: "Qwen3.5-4B", start: "<think>", end: "</think>", opens: true, call: CALL };
/// The model opens its thinking itself; every tag is one token, as in the models
const GEMMA: Format = Format {
    vocab: "gemma-4",
    template: "google-gemma-4-31B-it",
    start: "<|channel>thought",
    end: "<channel|>",
    opens: false,
    call: "<|tool_call>call:get_weather{city:<|\"|>Pune<|\"|>}<tool_call|>",
};
/// A lazy grammar, and a call tag of several tokens (here over the vocabulary of Qwen3.5: its own is not in the
/// repository)
const DEEPSEEK: Format = Format {
    vocab: "qwen35",
    template: "deepseek-ai-DeepSeek-V3.2",
    start: "<think>",
    end: "</think>",
    opens: true,
    call: "<｜DSML｜function_calls>\n<｜DSML｜invoke name=\"get_weather\">\n<｜DSML｜parameter name=\"city\" string=\"true\">Pune</｜DSML｜parameter>\n</｜DSML｜invoke>\n</｜DSML｜function_calls>",
};

/// The vocabulary, freed last
struct Vocab(*mut c_void);

impl Drop for Vocab {
    fn drop(&mut self) {
        // SAFETY: loaded by `Vocab::load`, freed once
        unsafe { ffi::llama_model_free(self.0) }
    }
}

impl Vocab {
    fn load(name: &str) -> Self {
        let path = CString::new(format!("{}/llama.cpp/models/ggml-vocab-{name}.gguf", env!("CARGO_MANIFEST_DIR"))).unwrap();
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

/// `answer_in` for Qwen3.5 with a budget no test reaches
fn answer(script: &[&str], watch: impl FnMut(&Sequence)) -> anyhow::Result<Answer> {
    answer_in(&QWEN, 500, script, watch)
}

/// The generation loop's order (`decode::generate`) without a model: the model wants the tokens of `script[0]`
/// and then its end; each time its thinking is closed for it, it goes on with the next text. `budget` is the
/// hard limit of its thinking. `watch` sees the state after every kept token.
fn answer_in(format: &Format, budget: usize, script: &[&str], mut watch: impl FnMut(&Sequence)) -> anyhow::Result<Answer> {
    let model = Vocab::load(format.vocab);
    let vocab = model.vocab();
    let template = std::fs::read_to_string(format!("{}/llama.cpp/models/templates/{}.jinja", env!("CARGO_MANIFEST_DIR"), format.template))?;
    let tools = ChatTools::new(model.0, Some(&template)).unwrap();
    let apply = tools.apply(&json!({"messages": [{"role": "user", "content": "Weather in Pune?"}], "tools": [{"type": "function", "function": {
        "name": "get_weather", "description": "d", "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]}))?;
    let parser = ChatParser::new(&tools, &apply)?;
    let mut think = ThinkPlan { enable: true, zero_budget: false, suppress: false, start_tag: format.start.into(), end_tag: format.end.into(), also_ends: Vec::new() };
    think.read_end_tags(&apply);
    let lazy = apply["grammar_lazy"] == json!(true);
    let rules = Rules {
        think_start_tag: &think.start_tag,
        think_end_tag: &think.end_tag,
        also_ends: &think.also_ends,
        suppress_thinking: false,
        native_parser: Some(&parser),
        native_tools: true,
        additional_stops: &[],
        req_stops: &[],
        template_strict: !lazy,
        grammar_lazy: lazy,
    };
    // SAFETY: every handle lives until the end of this function and stays on this thread; the chain and the
    // grammar are freed once, before the vocabulary
    unsafe {
        let grammar = tool_grammar(vocab, &apply);
        assert!(!grammar.is_null());
        let greedy = ffi::llama_sampler_chain_init(ffi::LlamaSamplerChainParams { no_perf: true });
        ffi::llama_sampler_chain_add(greedy, ffi::llama_sampler_init_greedy());
        let close = think.close_text(None);
        let tags = ThinkTags { start: &think.start_tag, end: &think.end_tag, also_ends: &think.also_ends, forced: &close };
        let (chain, gate) = ReasoningHandle::wrap(greedy, vocab, grammar, tags, budget, format.opens)?;
        let mut seq = Sequence::new(Vec::new(), 0, ContextReport::default(), Output::new(&rules));
        set_grammar(&mut seq.grammar_active, grammar, vocab, !lazy || !format.opens, "");
        seq.think.in_block = format.opens;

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
            gate.follow(seq.think.in_block);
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

/// Gemma 4 (its own tags, a strict grammar) and DeepSeek (a lazy grammar) open a call inside the thinking too
#[test]
fn other_formats_end_the_thinking_at_a_call() {
    for (format, thinking) in [(&GEMMA, "<|channel>thought\nPune it is.\n"), (&DEEPSEEK, "Pune it is.\n\n")] {
        for budget in [500, 30] {
            let answer = answer_in(format, budget, &[&format!("{thinking}{}", format.call)], |_| {}).unwrap_or_else(|e| panic!("{} {budget}: {e}", format.template));
            assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{} {budget}: {}", format.template, answer.sent);
            assert!(answer.sent.starts_with(&format!("{thinking}{}", format.end)), "{}", answer.sent);
            // And after thinking the model closed itself
            let answer = answer_in(format, budget, &[&format!("{thinking}{}{}", format.end, format.call)], |_| {}).unwrap_or_else(|e| panic!("{} {budget}: {e}", format.template));
            assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{} {budget}: {}", format.template, answer.sent);
        }
    }
}

/// The tag of a call can end inside a token (`>\n`), where the gate, which compares tokens, does not see it: it
/// must not go on counting the call as thinking and write the closing text into it
#[test]
fn a_call_is_not_counted_against_the_thinking_budget() {
    let answer = answer_in(&QWEN, 12, &[&format!("Pune it is.\n{CALL}")], |_| {}).unwrap();
    assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{}", answer.sent);
}

/// Nor does a thinking tag in an argument start a budget that ends in the middle of the argument
#[test]
fn a_thinking_tag_in_an_argument_starts_no_budget() {
    let city = "<think> one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen";
    let answer = answer_in(&QWEN, 12, &[&format!("Pune.\n</think>\n\n{}", CALL.replace("Pune", city))], |_| {}).unwrap();
    assert_eq!((calls(&answer.sent), answer.ended_by), (1, "model"), "{}", answer.sent);
    assert!(answer.sent.contains(&format!("{{\"city\":\"{city}\"}}")), "{}", answer.sent);
}

/// The budget itself still closes thinking that goes on
#[test]
fn thinking_past_the_budget_is_closed() {
    let answer = answer_in(&QWEN, 12, &["one two three four five six seven eight nine ten eleven twelve thirteen fourteen"], |_| {}).unwrap();
    assert!(answer.sent.starts_with("one two three four five six seven eight nine ten eleven twelve\n"), "{}", answer.sent);
    assert!(answer.sent.ends_with("</think> thirteen fourteen") || answer.sent.ends_with("</think>thirteen fourteen"), "{}", answer.sent);
}

/// A closing text may hold an end token (a request's own budget message). llama.cpp aborts the process when a
/// grammar is given one it does not take, so asking must not do that
#[test]
fn asking_a_grammar_about_an_end_token_is_only_a_no() {
    let model = Vocab::load(QWEN.vocab);
    let vocab = model.vocab();
    // SAFETY: as in `answer_in`
    unsafe {
        let grammar = tool_grammar(vocab, &json!({"grammar": "root ::= \"yes\"", "grammar_lazy": false, "triggers": []}));
        let mut active = false;
        set_grammar(&mut active, grammar, vocab, true, "");
        let end = std::ffi::CStr::from_ptr(ffi::llama_vocab_get_text(vocab, ffi::llama_vocab_eos(vocab))).to_str().unwrap().to_string();
        assert!(crate::ffi::sampler::takes(grammar, vocab, "yes"));
        assert!(!crate::ffi::sampler::takes(grammar, vocab, "no"));
        assert!(!crate::ffi::sampler::takes(grammar, vocab, &end));
        assert!(!crate::ffi::sampler::takes(grammar, vocab, &format!("ye{end}")));
        assert!(crate::ffi::sampler::takes(grammar, vocab, &format!("yes{end}")));
        ffi::llama_sampler_free(grammar);
    }
}

/// A grammar that refuses the replayed end of the thinking stays as it was. After a throw it would hold no
/// position any more, and llama.cpp aborts the process when such a grammar is asked for the next token
#[test]
fn a_grammar_that_refuses_the_replayed_tag_still_works() {
    let model = Vocab::load(QWEN.vocab);
    let vocab = model.vocab();
    let yes = model.tokens("yes")[0];
    // SAFETY: as in `answer_in`
    unsafe {
        let grammar = tool_grammar(vocab, &json!({"grammar": "root ::= \"yes\"", "grammar_lazy": false, "triggers": []}));
        let mut active = false;
        set_grammar(&mut active, grammar, vocab, true, "</think>");
        let chain = ffi::llama_sampler_chain_init(ffi::LlamaSamplerChainParams { no_perf: true });
        ffi::llama_sampler_chain_add(chain, ffi::llama_sampler_init_greedy());
        let logits = vec![0.0; ffi::llama_vocab_n_tokens(vocab) as usize];
        assert!(sample_logits(chain, grammar, &logits).unwrap().is_some());
        ffi::llama_sampler_free(chain);
        ffi::llama_sampler_free(grammar);

        // A tag it takes moves it on
        let grammar = tool_grammar(vocab, &json!({"grammar": "root ::= \"</think>\" \"yes\"", "grammar_lazy": false, "triggers": []}));
        active = false;
        set_grammar(&mut active, grammar, vocab, true, "</think>");
        assert!(crate::ffi::sampler::accept(grammar, yes).is_ok());
        ffi::llama_sampler_free(grammar);
    }
}

/// llama.cpp's exception comes back as an error of the request
#[test]
fn a_token_the_grammar_refuses_is_an_error_and_not_the_end_of_the_process() {
    let model = Vocab::load(QWEN.vocab);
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
