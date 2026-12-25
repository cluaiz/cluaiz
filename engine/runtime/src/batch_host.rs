//! The host's side of shared steps (`llama_engine::native::batch`): with more than one slot loaded
//! (`serving.slots`), a text request becomes a `Job` in the host's queue instead of taking the model
//! alone, and one scheduler thread steps every running request together.
//!
//! Flow: `EngineHost::dispatch_request` → `submit` (the first request starts the scheduler thread) →
//! the thread takes the session lock for one step at a time (admit waiting requests into free slots, one
//! shared decode, a piece of one prompt) → each request's text goes to its own stream, and its reports to the host's
//! "last generation" fields when it ends. With nothing to do for `IDLE` the thread ends; the next
//! request starts it again.
//!
//! Not here: media prompts, continuations (`[PIVOT_CONTINUE]`), saved session KV, unloads and the
//! benchmark run alone on the model after `Queue::exclusive` (they use the first slot or the whole
//! context). A session's saved KV is not restored or saved for shared-step requests (each slot keeps its
//! own prefix in memory instead).

use super::error_token;
use llama_engine::native::batch::{Exclusive, Job, JobDone, Next, Queue, Scheduler};
use llama_engine::native::session::NativeSession;
use llama_engine::{ContextReport, GenerationTimings, ThinkingReport};
use cluaiz_models::types::StructuralDNA;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, Mutex};

/// How long the scheduler thread waits for a request before it ends
const IDLE: Duration = Duration::from_millis(500);

/// Where a finished request leaves its reports (the host's "last generation" fields)
pub(crate) struct Reports {
    pub timings: Arc<Mutex<Option<GenerationTimings>>>,
    pub thinking: Arc<Mutex<Option<ThinkingReport>>>,
    pub context: Arc<Mutex<Option<ContextReport>>>,
    pub request_context: Option<tokio::sync::OwnedMutexGuard<Option<ContextReport>>>,
}

/// What the scheduler thread needs from the host
#[derive(Clone)]
pub(crate) struct Shared {
    pub session: Arc<Mutex<Option<NativeSession>>>,
    pub dna: Arc<Mutex<StructuralDNA>>,
    pub queue: Arc<Queue>,
    /// Load key of the loaded model (None: none loaded)
    pub fingerprint: Arc<Mutex<Option<String>>>,
    /// Slots of the loaded model (1 when none is loaded)
    pub slots: Arc<AtomicU32>,
}

/// A text request as a job: its text goes to `tx`, its end to the reports. `keep` lives until it ends
/// (a media lease). It stops on its own `cancel`; a request without one (the CLI) stops on Ctrl+C
/// (`GLOBAL_CANCEL_SIGNAL`), as on the path alone.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_job(
    prompt: String,
    key: Option<String>,
    max_tokens: usize,
    cancel: Option<Arc<AtomicBool>>,
    skip: Option<Arc<AtomicBool>>,
    tx: mpsc::Sender<String>,
    mut reports: Reports,
    keep: Option<Box<dyn std::any::Any + Send>>,
) -> Job {
    let tx_text = tx.clone();
    let stop = cancel.clone();
    let mut fault = crate::fault::Fault::of(&prompt);
    Job {
        prompt,
        max_tokens,
        key,
        callback: Box::new(move |token: String| {
            if stop.as_deref().unwrap_or(&cluaiz_core::GLOBAL_CANCEL_SIGNAL).load(Ordering::SeqCst) {
                return false;
            }
            fault.piece();
            tx_text.blocking_send(token).is_ok()
        }),
        cancel: cancel.unwrap_or_default(),
        skip_reasoning: skip,
        done: Box::new(move |done: JobDone| {
            let _keep = keep;
            match done.result {
                Ok(()) => {
                    // Stored before the sender drops, so they are ready when the stream ends
                    *reports.timings.blocking_lock() = done.timings;
                    *reports.thinking.blocking_lock() = done.thinking;
                    if let Some(mut context) = reports.request_context.take() {
                        *context = done.context.clone();
                    }
                    *reports.context.blocking_lock() = done.context;
                }
                Err(e) => {
                    *reports.timings.blocking_lock() = None;
                    *reports.thinking.blocking_lock() = None;
                    *reports.context.blocking_lock() = None;
                    let _ = tx.blocking_send(error_token(e));
                }
            }
        }),
    }
}

/// Queues a job; starts the scheduler thread when none runs
pub(crate) fn submit(shared: &Shared, job: Job) {
    if shared.queue.submit(job) {
        spawn_scheduler(shared.clone());
    }
}

/// The scheduler thread: admit and step until the queue says to end
pub(crate) fn spawn_scheduler(shared: Shared) {
    tokio::task::spawn_blocking(move || {
        let mut scheduler = Scheduler::new();
        let slots = || shared.slots.load(Ordering::Acquire).max(1) as usize;
        let mut free = slots();
        loop {
            let jobs = match shared.queue.next(free, scheduler.running() > 0, IDLE) {
                Next::Exit => break,
                Next::Jobs(jobs) => jobs,
            };
            // One step per lock: other work on the session waits at most one step
            let mut guard = shared.session.blocking_lock();
            // A request prepared for another model (switched meanwhile) fails as on the path alone
            let loaded = shared.fingerprint.blocking_lock().clone();
            let (jobs, stale): (Vec<Job>, Vec<Job>) = jobs.into_iter().partition(|j| j.key.is_none() || (guard.is_some() && j.key == loaded));
            for job in stale {
                (job.done)(JobDone { result: Err(anyhow::anyhow!("Model/configuration changed before execution; retry")), context: None, thinking: None, timings: None, slot: -1 });
            }
            let Some(session) = guard.as_mut() else {
                scheduler.abort("No model loaded in EngineHost");
                for job in jobs {
                    (job.done)(JobDone { result: Err(anyhow::anyhow!("No model loaded in EngineHost")), context: None, thinking: None, timings: None, slot: -1 });
                }
                free = slots();
                continue;
            };
            let dna = shared.dna.blocking_lock();
            session.batch_admit(&mut scheduler, &dna, jobs);
            session.batch_step(&mut scheduler, &dna);
            drop(dna);
            free = session.batch_free(&scheduler);
        }
        tracing::debug!("🧵 [Batch] Scheduler idle; thread ends");
    });
}

/// Work that needs the model alone holds this: the shared-step requests have finished and no new one
/// starts. When it is dropped, requests that waited meanwhile get the scheduler.
pub(crate) struct Gate {
    exclusive: Option<Exclusive>,
    shared: Shared,
}

impl Gate {
    /// Blocking: waits for the running shared-step requests
    pub(crate) fn take(shared: Shared) -> Self {
        Self { exclusive: Some(shared.queue.exclusive()), shared }
    }

    /// The model already claimed by `Queue::alone`
    pub(crate) fn held(shared: Shared, exclusive: Exclusive) -> Self {
        Self { exclusive: Some(exclusive), shared }
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        if self.exclusive.take().is_some_and(Exclusive::release) {
            spawn_scheduler(self.shared.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_context_reports_stay_with_their_request_after_both_jobs_end() {
        let global = Arc::new(Mutex::new(None));
        let first = Arc::new(Mutex::new(None));
        let second = Arc::new(Mutex::new(None));
        for (context, n_tokens) in [(&first, 50), (&second, 100)] {
            let (tx, _) = mpsc::channel(1);
            let reports = Reports {
                timings: Default::default(),
                thinking: Default::default(),
                context: global.clone(),
                request_context: Some(context.clone().blocking_lock_owned()),
            };
            let job = text_job(String::new(), None, 100, None, None, tx, reports, None);
            (job.done)(JobDone {
                result: Ok(()),
                context: Some(ContextReport { n_tokens, ..Default::default() }),
                timings: None,
                thinking: None,
                slot: 0,
            });
        }
        assert_eq!(first.blocking_lock().as_ref().map(|r| r.n_tokens), Some(50));
        assert_eq!(second.blocking_lock().as_ref().map(|r| r.n_tokens), Some(100));
        assert_eq!(global.blocking_lock().as_ref().map(|r| r.n_tokens), Some(100));
    }

    /// One test, because `GLOBAL_CANCEL_SIGNAL` belongs to the whole process
    #[test]
    fn a_job_stops_on_its_own_flag_and_only_a_job_without_one_on_ctrl_c() {
        let job = |cancel: Option<Arc<AtomicBool>>| {
            let (tx, rx) = mpsc::channel(8);
            let reports = Reports { timings: Default::default(), thinking: Default::default(), context: Default::default(), request_context: None };
            (text_job(String::new(), None, 100, cancel, None, tx, reports, None), rx)
        };
        let (first, second) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (mut one, _rx1) = job(Some(first.clone()));
        let (mut two, mut rx2) = job(Some(second));
        let (mut cli, _rx3) = job(None);
        assert!((one.callback)("a".into()) && (two.callback)("b".into()) && (cli.callback)("c".into()));

        first.store(true, Ordering::SeqCst);
        assert!(!(one.callback)("a".into()), "a stopped request goes on");
        assert!((two.callback)("b".into()) && (cli.callback)("c".into()), "the stop of one request reached another");

        cluaiz_core::GLOBAL_CANCEL_SIGNAL.store(true, Ordering::SeqCst);
        let (with_flag, without) = ((two.callback)("d".into()), (cli.callback)("c".into()));
        cluaiz_core::GLOBAL_CANCEL_SIGNAL.store(false, Ordering::SeqCst);
        assert!(with_flag, "the process-wide signal stopped a request that has its own flag");
        assert!(!without, "Ctrl+C does not stop a request of the CLI");
        assert_eq!([rx2.try_recv(), rx2.try_recv(), rx2.try_recv()], [Ok("b".into()), Ok("b".into()), Ok("d".into())]);
    }
}
