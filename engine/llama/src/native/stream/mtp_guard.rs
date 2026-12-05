//! MTP guard (Auto mode, `NativeLlama::mtp_guard`): the first GUARD_PROBE steps of an answer decode one
//! token each without guesses and give this answer's plain speed (the drafter still reads each token, so
//! plain is measured a little slow: the guard leans to keeping MTP). Drafting steps are then timed;
//! every GUARD_JUDGE tokens from them, drafting slower than plain stops MTP for the rest of the answer.
//! A limit on the kept share would not do: a run on 2026-11-20 found the break-even between about 40%
//! kept (MoE, all on the GPU) and 85% (MoE, experts in RAM).

use tracing::info;

/// Plain steps the MTP guard times at the start of an answer, one token each
const GUARD_PROBE: usize = 8;
/// Tokens from drafting steps between two guard checks
const GUARD_JUDGE: u32 = 32;

/// Tokens and seconds of one kind of decode step
#[derive(Default)]
struct GuardSpan {
    tokens: u32,
    secs: f64,
}

impl GuardSpan {
    fn rate(&self) -> f64 {
        if self.secs > 0.0 { self.tokens as f64 / self.secs } else { 0.0 }
    }
}

/// The guard of one answer
#[derive(Default)]
pub(super) struct Guard {
    pub on: bool,
    plain: GuardSpan,
    draft: GuardSpan,
    probed: usize,
    step: Option<(std::time::Instant, i32, bool)>,
    /// MTP was stopped for this answer
    pub stopped: bool,
    /// The last judged speeds: (plain, drafting)
    pub rates: (Option<f64>, Option<f64>),
}

/// What the guard decided for the next step
pub(super) enum GuardStep {
    /// Drafting is slower than plain decoding: stop MTP for this answer
    Stop,
    /// Go on; `probing`: this step decodes without guesses
    Go { probing: bool },
}

impl Guard {
    pub fn new(on: bool) -> Self {
        Self { on, ..Default::default() }
    }

    /// The step that ends now goes into its span (`tokens_out` = tokens emitted so far); judged when
    /// enough was drafted. Called only while MTP drafts.
    pub fn step(&mut self, tokens_out: i32) -> GuardStep {
        let now = std::time::Instant::now();
        if let Some((started, tokens0, drafting)) = self.step.take() {
            let span = if drafting { &mut self.draft } else { &mut self.plain };
            span.tokens += (tokens_out - tokens0).max(0) as u32;
            span.secs += now.duration_since(started).as_secs_f64();
        }
        if self.draft.tokens >= GUARD_JUDGE && self.plain.secs > 0.0 && self.draft.secs > 0.0 {
            let (plain, drafting) = (self.plain.rate(), self.draft.rate());
            self.rates = (Some(plain), Some(drafting));
            self.draft = GuardSpan::default();
            if drafting < plain {
                self.stopped = true;
                info!("🔮 [MTP] Guard: {drafting:.1} t/s with guesses, {plain:.1} t/s without; no more guesses in this answer");
                return GuardStep::Stop;
            }
        }
        let probing = self.probed < GUARD_PROBE;
        self.probed += usize::from(probing);
        self.step = Some((now, tokens_out, !probing));
        GuardStep::Go { probing }
    }
}

/// The MTP numbers of one answer, once it drafted: logged, put in the report, and the answer's timings
/// measured here (llama.cpp counts every decode of more than one token as prompt processing)
pub(super) fn report(
    m: &crate::native::speculative::MtpDrafter,
    before: (u64, u64),
    seq: &mut super::sequence::Sequence,
    prompt_timings: Option<crate::native::core::GenerationTimings>,
    generation_started: std::time::Instant,
) -> Option<crate::native::core::GenerationTimings> {
    let (drafted, accepted) = m.totals();
    let (drafted, accepted) = (drafted - before.0, accepted - before.1);
    if drafted == 0 {
        return None;
    }
    info!("🔮 [MTP] {accepted} of {drafted} guessed tokens accepted ({:.0}%)", 100.0 * accepted as f64 / drafted as f64);
    seq.report.mtp = Some(crate::native::core::MtpReport {
        drafted,
        accepted,
        stopped: seq.guard.stopped,
        plain_tps: seq.guard.rates.0,
        drafting_tps: seq.guard.rates.1,
    });
    let prompt = prompt_timings?;
    let ms = generation_started.elapsed().as_secs_f64() * 1000.0;
    let n = seq.tokens_out;
    Some(crate::native::core::GenerationTimings { predicted_n: n, predicted_ms: ms, predicted_per_second: if ms > 0.0 { n as f64 * 1000.0 / ms } else { 0.0 }, ..prompt })
}
