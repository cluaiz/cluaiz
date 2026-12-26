//! Several requests on one loaded model at once, as llama-server's slots do (tools/server/server-context.cpp,
//! `update_slots`): every step puts the next token of each generating slot into one batch, runs one
//! `llama_decode` over all of them, and samples each slot from its own row of the logits.
//!
//! Flow of one step (`Scheduler::step`):
//! 1. Admit: each waiting request takes a free slot (the one whose last request shares the longest start
//!    with it, so a follow-up turn reuses its KV) and its prompt is rendered and fitted
//!    (`stream::run::prepare`, the same code as a request alone).
//! 2. Advance: each generating slot keeps its sampled token (limits, stops, the text sent out, room in the
//!    context: `Active::advance`, the checks of `decode::generate`) and puts it into the batch.
//! 3. Decode the batch once; each slot samples its next token from its row.
//! 4. Finished slots end their text, keep their tokens for the next request and report.
//! 5. Read one piece of one prompt into its slot (`next_prompt` says which, `piece` how much). After its
//!    last piece the first token is sampled at once, and the slot generates from the next step on.
//!
//! A prompt is read between the steps and not in their batch, as llama-server does it: the answers of the
//! others are then computed as if nobody read. MTP does not draft and media prompts do not come here (both
//! follow one sequence; the host runs them alone, `Queue::exclusive`).
//!
//! The host holds the model lock for one step at a time, so other work on the session (loading checks,
//! template tags) waits at most one step. Work that changes the model or the KV outside the slots (load,
//! unload, media, a continuation) first takes `Queue::exclusive`, which stops new admissions and waits
//! until the running requests have finished.

use crate::native::context::SafeBatch;
use crate::native::core::{ContextReport, GenerationTimings, NativeLlama, ThinkingReport};
use crate::native::stream::prefill::Read;
use crate::native::stream::run::{finish, prepare, Active, Prepared};
use cluaiz_core::chat::Turn;
use cluaiz_models::types::StructuralDNA;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One request for the shared steps
pub struct Job {
    pub prompt: String,
    pub max_tokens: usize,
    /// The load key the request was prepared for; the host checks it against the loaded model before
    /// the request takes a slot (None: any model)
    pub key: Option<String>,
    /// Receives the answer's text; false stops the answer
    pub callback: cluaiz_core::contracts::StreamCallback,
    pub cancel: Arc<AtomicBool>,
    pub skip_reasoning: Option<Arc<AtomicBool>>,
    /// Called once when the request has ended (after its last text)
    pub done: Box<dyn FnOnce(JobDone) + Send>,
}

/// How a request ended
pub struct JobDone {
    pub result: anyhow::Result<()>,
    pub context: Option<ContextReport>,
    pub thinking: Option<ThinkingReport>,
    /// This request's own numbers: prompt wall time and generation wall time (llama.cpp's counters cover
    /// every slot of the step)
    pub timings: Option<GenerationTimings>,
    /// The slot it ran in
    pub slot: i32,
}

/// What the scheduler gets from the queue
pub enum Next {
    /// Requests to admit (possibly none)
    Jobs(Vec<Job>),
    /// Nothing waits and nothing runs: the scheduler ends (the queue knows it is not serving any more)
    Exit,
}

#[derive(Default)]
struct QueueState {
    jobs: VecDeque<Job>,
    /// A scheduler is running
    serving: bool,
    /// Exclusive work waits or runs: no admissions, no new scheduler
    exclusive: usize,
}

/// Requests waiting for a slot, and the gate for work that needs the model alone
#[derive(Default)]
pub struct Queue {
    state: Mutex<QueueState>,
    changed: Condvar,
}

impl Queue {
    fn lock(&self) -> std::sync::MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a request. true: no scheduler runs, the caller starts one (`Scheduler` + `Queue::next`)
    pub fn submit(&self, job: Job) -> bool {
        let mut state = self.lock();
        state.jobs.push_back(job);
        self.changed.notify_all();
        if state.serving || state.exclusive > 0 {
            return false;
        }
        state.serving = true;
        true
    }

    /// Requests for at most `free` slots. With nothing running (`running` false) it waits up to `idle`
    /// for one; when none comes, or exclusive work waits, the scheduler ends (`Next::Exit`).
    pub fn next(&self, free: usize, running: bool, idle: Duration) -> Next {
        let mut state = self.lock();
        if !running && state.jobs.is_empty() && state.exclusive == 0 {
            state = self.changed.wait_timeout_while(state, idle, |s| s.jobs.is_empty() && s.exclusive == 0).map(|(s, _)| s).unwrap_or_else(|e| e.into_inner().0);
        }
        if state.exclusive > 0 || (!running && state.jobs.is_empty()) {
            if running {
                return Next::Jobs(Vec::new());
            }
            state.serving = false;
            self.changed.notify_all();
            return Next::Exit;
        }
        let n = free.min(state.jobs.len());
        Next::Jobs(state.jobs.drain(..n).collect())
    }

    /// The model alone for one request, only when nothing else runs or waits: no scheduler, no
    /// waiting request, no other exclusive work (an MTP request that keeps its drafter). The check and
    /// the claim happen under one lock, so two requests at once never both get it, and a request
    /// arriving while one runs alone queues for shared steps instead (run 115: "idle" did not count
    /// the request running alone, so every MTP request ran one after the other).
    pub fn alone(self: &Arc<Self>) -> Option<Exclusive> {
        let mut state = self.lock();
        if state.serving || !state.jobs.is_empty() || state.exclusive > 0 {
            return None;
        }
        state.exclusive += 1;
        Some(Exclusive { queue: Arc::clone(self), released: false })
    }

    /// Requests waiting for a slot
    pub fn waiting(&self) -> usize {
        self.lock().jobs.len()
    }

    /// Waits until no scheduler runs and keeps new ones from starting until the guard is released.
    /// Blocking: call it from a blocking thread.
    pub fn exclusive(self: &Arc<Self>) -> Exclusive {
        let mut state = self.lock();
        state.exclusive += 1;
        self.changed.notify_all();
        let _state = self.changed.wait_while(state, |s| s.serving).unwrap_or_else(|e| e.into_inner());
        Exclusive { queue: Arc::clone(self), released: false }
    }
}

/// The model belongs to exclusive work while this lives
pub struct Exclusive {
    queue: Arc<Queue>,
    released: bool,
}

impl Exclusive {
    /// Ends the exclusive work. true: requests waited meanwhile and no scheduler runs: the caller starts one
    pub fn release(mut self) -> bool {
        self.released = true;
        self.end()
    }

    fn end(&self) -> bool {
        let mut state = self.queue.lock();
        state.exclusive = state.exclusive.saturating_sub(1);
        self.queue.changed.notify_all();
        if state.exclusive == 0 && !state.serving && !state.jobs.is_empty() {
            state.serving = true;
            return true;
        }
        false
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        if !self.released && self.end() {
            // Nobody starts the scheduler for the waiting requests: they end with an error rather than wait
            let jobs: Vec<Job> = {
                let mut state = self.queue.lock();
                state.serving = false;
                state.jobs.drain(..).collect()
            };
            for job in jobs {
                fail(job, -1, anyhow::anyhow!("The model was busy with exclusive work; retry"));
            }
        }
    }
}

/// One request in a slot
struct Running {
    active: Box<Active>,
    next: i32,
    callback: cluaiz_core::contracts::StreamCallback,
    cancel: Arc<AtomicBool>,
    skip: Option<Arc<AtomicBool>>,
    done: Box<dyn FnOnce(JobDone) + Send>,
    prompt_ms: f64,
    generation_started: Instant,
    ended: bool,
    /// The samplers failed: the request ends with this instead of an answer
    error: Option<anyhow::Error>,
}

/// One request whose prompt is read, in a slot
struct Reader {
    prepared: Box<Prepared>,
    callback: cluaiz_core::contracts::StreamCallback,
    cancel: Arc<AtomicBool>,
    skip: Option<Arc<AtomicBool>>,
    done: Box<dyn FnOnce(JobDone) + Send>,
    started: Instant,
}

/// The time one piece of a prompt may take while others wait for their next token or a call may begin: a
/// spoken answer goes on after it without a gap that is heard
const PIECE_TIME: Duration = Duration::from_millis(500);
/// Pieces are at least this long, however slow the machine is: a decode has a cost of its own, with
/// layers in RAM above all
const PIECE_MIN: usize = 64;

/// Tokens of the next piece, from the speed of the pieces before it (0: not known yet)
fn piece(tokens_per_second: f64) -> usize {
    let tokens = (tokens_per_second * PIECE_TIME.as_secs_f64()) as usize;
    (tokens / PIECE_MIN * PIECE_MIN).max(PIECE_MIN)
}

/// Which of the waiting prompts goes on, as (whose turn, stopped) in the order they came. A stopped one ends
/// at once; then a spoken turn, a chat, a job. While a spoken turn is read or `talks` (is answered), no job
/// goes on.
fn next_prompt(waiting: impl Iterator<Item = (Turn, bool)>, talks: bool) -> Option<usize> {
    waiting.enumerate().filter(|(_, (turn, stopped))| *stopped || *turn != Turn::Job || !talks).min_by_key(|(_, (turn, stopped))| (!stopped, *turn)).map(|(i, _)| i)
}

/// The slots' requests between steps. Owned by the host's scheduler thread; every call takes the model.
pub struct Scheduler {
    running: Vec<Running>,
    /// In the order they came
    readers: Vec<Reader>,
    batch: Option<SafeBatch>,
    /// Prompt speed of the last piece, for the length of the next
    prompt_speed: f64,
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

fn fail(job: Job, slot: i32, error: anyhow::Error) {
    (job.done)(JobDone { result: Err(error), context: None, thinking: None, timings: None, slot });
}

fn per_second(n: i32, ms: f64) -> f64 {
    if ms > 0.0 { n as f64 * 1000.0 / ms } else { 0.0 }
}

impl Scheduler {
    pub fn new() -> Self {
        Self { running: Vec::new(), readers: Vec::new(), batch: None, prompt_speed: 0.0 }
    }

    /// Requests in a slot: generating, or their prompt is read
    pub fn running(&self) -> usize {
        self.running.len() + self.readers.len()
    }

    /// Slots without a request
    pub fn free(&self, llama: &NativeLlama) -> usize {
        (llama.n_slots as usize).saturating_sub(self.running())
    }

    /// Ends every running request with `error` (the model went away). Their samplers are freed here.
    pub fn abort(&mut self, error: &str) {
        let running = self.running.drain(..).map(|r| (r.done, r.active.seq_id));
        for (done, slot) in running.chain(self.readers.drain(..).map(|r| (r.done, r.prepared.seq_id))) {
            done(JobDone { result: Err(anyhow::anyhow!("{error}")), context: None, thinking: None, timings: None, slot });
        }
    }

    /// The free slot for `prompt` (`slot::choose`)
    fn pick_slot(&self, llama: &NativeLlama, prompt: &str) -> Option<i32> {
        let busy = |id: i32| self.running.iter().map(|r| r.active.seq_id).chain(self.readers.iter().map(|r| r.prepared.seq_id)).any(|busy| busy == id);
        crate::native::slot::choose(llama.slots.iter().filter(|s| !busy(s.id)), prompt)
    }

    /// Puts `jobs` into free slots; `step` reads their prompts
    ///
    /// # Safety
    /// `llama` holds a loaded model and context, the same for every call while requests run.
    pub unsafe fn admit(&mut self, llama: &mut NativeLlama, dna: &StructuralDNA, jobs: Vec<Job>) {
        let capacity = (llama.n_batch as usize).max(llama.n_slots as usize) as i32;
        self.batch.get_or_insert_with(|| SafeBatch { batch: crate::ffi::llama_cpp::llama_batch_init(capacity, 0, 1) });
        for job in jobs {
            let Some(seq_id) = self.pick_slot(llama, &job.prompt) else {
                fail(job, -1, anyhow::anyhow!("No free slot"));
                continue;
            };
            let Job { prompt, max_tokens, callback, cancel, skip_reasoning, done, .. } = job;
            let cached = std::mem::take(&mut llama.slot_mut(seq_id).tokens);
            tracing::info!("🧵 [Batch] Slot {} takes a request ({} tokens of its last one in the KV, {} running)", seq_id, cached.len(), self.running());
            let started = Instant::now();
            let outcome = prepare(llama, &prompt, max_tokens, dna, &cached, None, seq_id);
            let used = 1 + llama.slots.iter().map(|s| s.used).max().unwrap_or(0);
            let slot = llama.slot_mut(seq_id);
            (slot.prompt, slot.used) = (prompt, used);
            match outcome {
                Err(e) => {
                    // The slot's KV is unknown after a failed prompt: its next request starts from nothing
                    if e.is::<crate::native::core::ContextExceeded>() {
                        llama.slot_mut(seq_id).tokens = cached;
                    }
                    done(JobDone { result: Err(e), context: None, thinking: None, timings: None, slot: seq_id });
                }
                Ok(prepared) => self.readers.push(Reader { prepared: Box::new(prepared), callback, cancel, skip: skip_reasoning, done, started }),
            }
        }
    }

    /// One step: every generating request gets its next token, then one prompt is read a piece further
    ///
    /// # Safety
    /// Same model and context as `admit`.
    pub unsafe fn step(&mut self, llama: &mut NativeLlama, dna: &StructuralDNA) {
        self.generate(llama);
        self.read(llama, dna);
    }

    /// Reads the next piece of one prompt; after its last piece the request generates
    unsafe fn read(&mut self, llama: &mut NativeLlama, dna: &StructuralDNA) {
        let talks = self.running.iter().map(|r| r.active.turn()).chain(self.readers.iter().map(|r| r.prepared.turn())).any(|turn| turn == Turn::Spoken);
        let waiting = self.readers.iter().map(|r| (r.prepared.turn(), r.cancel.load(std::sync::atomic::Ordering::SeqCst)));
        let Some(i) = next_prompt(waiting, talks) else { return };
        let Some(batch) = self.batch.as_mut() else { return };
        let r = &mut self.readers[i];
        // Whole chunks, as for a request alone, while nobody waits for a token. A job is read in pieces also
        // then: a question may come in the middle of one
        let whole = self.running.is_empty() && r.prepared.turn() != Turn::Job;
        let cap = if whole { usize::MAX } else { piece(self.prompt_speed) };
        let (left, began) = (r.prepared.left(), Instant::now());
        let outcome = r.prepared.read(llama, &mut batch.batch, cap, Some(&r.cancel));
        let read = left.saturating_sub(r.prepared.left());
        // A short rest of a prompt says nothing about the speed
        if read >= PIECE_MIN {
            self.prompt_speed = read as f64 / began.elapsed().as_secs_f64().max(1e-6);
        }
        if matches!(outcome, Ok(Read::More)) {
            return;
        }
        let Reader { prepared, mut callback, cancel, skip, done, started } = self.readers.remove(i);
        let seq_id = prepared.seq_id;
        let ready = match outcome {
            Ok(Read::Stopped) => {
                let kept = prepared.stopped(llama);
                let slot = llama.slot_mut(seq_id);
                slot.tokens = kept;
                return done(JobDone { result: Ok(()), context: slot.last_context.clone(), thinking: None, timings: None, slot: seq_id });
            }
            Ok(_) => prepared.complete(llama, dna, &mut *callback),
            Err(e) => Err(e),
        };
        match ready {
            // The slot's KV is unknown after a failed prompt: its next request starts from nothing
            Err(e) => done(JobDone { result: Err(e), context: None, thinking: None, timings: None, slot: seq_id }),
            Ok(active) => {
                let mut active = Box::new(active);
                let prompt_ms = started.elapsed().as_secs_f64() * 1000.0;
                let next = match active.first(llama, skip.as_deref()) {
                    Ok(next) => next,
                    // Its slot's tokens were taken when the request came: the next request starts from nothing
                    Err(e) => return done(JobDone { result: Err(e), context: None, thinking: None, timings: None, slot: seq_id }),
                };
                self.running.push(Running { active, next, callback, cancel, skip, done, prompt_ms, generation_started: Instant::now(), ended: false, error: None });
            }
        }
    }

    /// Every generating request keeps its token, one decode for all, each samples its next token; finished
    /// requests report
    unsafe fn generate(&mut self, llama: &mut NativeLlama) {
        use crate::ffi::llama_cpp;
        let Some(batch) = self.batch.as_mut() else { return };
        let batch = &mut batch.batch;
        batch.n_tokens = 0;
        let mut rows: Vec<(usize, i32)> = Vec::with_capacity(self.running.len());
        for (i, r) in self.running.iter_mut().enumerate() {
            match r.active.advance(llama, r.next, r.skip.as_deref(), Some(&r.cancel), &mut *r.callback) {
                Ok(Some(token)) => {
                    let row = batch.n_tokens;
                    *batch.token.add(row as usize) = token;
                    *batch.pos.add(row as usize) = r.active.n_cur();
                    *batch.n_seq_id.add(row as usize) = 1;
                    *(*batch.seq_id.add(row as usize)).add(0) = r.active.seq_id;
                    *batch.logits.add(row as usize) = 1;
                    batch.n_tokens += 1;
                    rows.push((i, row));
                }
                Ok(None) => r.ended = true,
                Err(e) => (r.ended, r.error) = (true, Some(e)),
            }
        }
        if batch.n_tokens > 0 {
            let code = llama_cpp::llama_decode(llama.ctx_ptr, *batch);
            if code != 0 {
                tracing::error!("❌ [Batch] llama_decode failed for a step of {} slots", rows.len());
                for (i, _) in &rows {
                    let r = &mut self.running[*i];
                    r.error = crate::native::stream::decode::fatal_decode(code);
                    r.active.stop_with("error");
                    r.ended = true;
                }
            } else {
                for (i, row) in rows {
                    let r = &mut self.running[i];
                    r.active.decoded(row);
                    match r.active.next(llama, r.skip.as_deref()) {
                        Ok(next) => r.next = next,
                        Err(e) => (r.ended, r.error) = (true, Some(e)),
                    }
                }
            }
        }
        // Finished requests end their text, keep their slot's tokens and report
        let mut i = 0;
        while i < self.running.len() {
            if !self.running[i].ended {
                i += 1;
                continue;
            }
            let mut r = self.running.swap_remove(i);
            let seq_id = r.active.seq_id;
            if let Some(e) = r.error.take() {
                tracing::error!("❌ [Batch] Slot {} ended with an error: {e}", seq_id);
                (r.done)(JobDone { result: Err(e), context: None, thinking: None, timings: None, slot: seq_id });
                continue;
            }
            let generated = r.active.tokens_out();
            let processed = r.active.processed_tokens() as i32;
            let generation_ms = r.generation_started.elapsed().as_secs_f64() * 1000.0;
            let timings = GenerationTimings {
                prompt_n: processed,
                prompt_ms: r.prompt_ms,
                prompt_per_second: per_second(processed, r.prompt_ms),
                predicted_n: generated,
                predicted_ms: generation_ms,
                predicted_per_second: per_second(generated, generation_ms),
            };
            let history = finish(llama, *r.active, Some(timings), &mut *r.callback);
            tracing::info!("🧵 [Batch] Slot {} finished: {} tokens in {:.0} ms ({:.1} t/s), {} still running", seq_id, generated, generation_ms, timings.predicted_per_second, self.running.len());
            let slot = llama.slot_mut(seq_id);
            slot.tokens = history;
            (r.done)(JobDone { result: Ok(()), context: slot.last_context.clone(), thinking: slot.last_thinking.clone(), timings: Some(timings), slot: seq_id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(done: Arc<Mutex<Vec<String>>>) -> Job {
        Job {
            prompt: String::new(),
            max_tokens: 1,
            key: None,
            callback: Box::new(|_| true),
            cancel: Arc::new(AtomicBool::new(false)),
            skip_reasoning: None,
            done: Box::new(move |d| done.lock().unwrap().push(format!("{:?}", d.result.err().map(|e| e.to_string())))),
        }
    }

    #[test]
    fn first_request_starts_the_scheduler_and_idle_ends_it() {
        let q = Queue::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        assert!(q.submit(job(seen.clone())));
        assert!(!q.submit(job(seen.clone())), "a running scheduler takes the second request");
        let Next::Jobs(jobs) = q.next(1, false, Duration::from_millis(1)) else { panic!("jobs wait") };
        assert_eq!((jobs.len(), q.waiting()), (1, 1));
        let Next::Jobs(jobs) = q.next(4, true, Duration::from_millis(1)) else { panic!("one waits") };
        assert_eq!(jobs.len(), 1);
        assert!(matches!(q.next(4, false, Duration::from_millis(1)), Next::Exit));
        assert!(q.submit(job(seen)), "after the scheduler ended, a request starts a new one");
    }

    #[test]
    fn a_spoken_turn_is_read_first_and_no_job_while_it_lasts() {
        use cluaiz_core::chat::Turn::{Chat, Job, Spoken};
        let next = |waiting: &[(Turn, bool)], talks| next_prompt(waiting.iter().copied(), talks);
        assert_eq!(next(&[], false), None);
        assert_eq!(next(&[(Job, false), (Chat, false), (Spoken, false), (Spoken, false)], true), Some(2), "the first of the spoken ones");
        assert_eq!(next(&[(Job, false), (Chat, false), (Chat, false)], false), Some(1));
        assert_eq!(next(&[(Job, false), (Job, false)], false), Some(0));
        assert_eq!(next(&[(Job, false), (Job, false)], true), None, "a call is answered");
        assert_eq!(next(&[(Job, false), (Chat, false)], true), Some(1), "a chat goes on beside the call");
        assert_eq!(next(&[(Spoken, false), (Job, true)], true), Some(1), "a stopped one ends at once");
    }

    #[test]
    fn a_piece_takes_half_a_second_and_is_never_tiny() {
        assert_eq!((piece(0.0), piece(20.0), piece(127.0)), (64, 64, 64));
        assert_eq!((piece(300.0), piece(4000.0)), (128, 1984));
    }

    #[test]
    fn exclusive_work_stops_admission_and_restarts_the_queue() {
        let q = Arc::new(Queue::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        assert!(q.submit(job(seen.clone())));
        let Next::Jobs(_) = q.next(1, false, Duration::from_millis(1)) else { panic!() };
        // The scheduler runs one request; exclusive work waits for it on another thread
        let q2 = q.clone();
        let waiter = std::thread::spawn(move || {
            let gate = q2.exclusive();
            gate.release()
        });
        std::thread::sleep(Duration::from_millis(20));
        assert!(!q.submit(job(seen.clone())), "no scheduler starts while exclusive work waits");
        // While exclusive work waits, the running scheduler gets no new requests and then ends
        let Next::Jobs(none) = q.next(4, true, Duration::from_millis(1)) else { panic!() };
        assert!(none.is_empty());
        assert!(matches!(q.next(4, false, Duration::from_millis(1)), Next::Exit));
        assert!(waiter.join().unwrap(), "the waiting request needs a new scheduler after the exclusive work");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn only_one_request_runs_alone_and_the_next_queues_for_shared_steps() {
        let q = Arc::new(Queue::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let first = q.alone().expect("nothing runs: the first request may run alone");
        assert!(q.alone().is_none(), "a second request while one runs alone does not run alone too");
        assert!(!q.submit(job(seen.clone())), "it queues; no scheduler starts while the first runs alone");
        assert!(first.release(), "when the first ends, the waiting request needs a scheduler");
        let Next::Jobs(jobs) = q.next(4, false, Duration::from_millis(1)) else { panic!("the queued request runs") };
        assert_eq!(jobs.len(), 1);
        assert!(q.alone().is_none(), "a scheduler runs: no request runs alone");
        assert!(matches!(q.next(4, false, Duration::from_millis(1)), Next::Exit));
        assert!(q.alone().is_some(), "all quiet again: the next request may run alone");
    }
}
