//! After an answer that called no function: does work the user asked for, or was promised, still have to be
//! given out? A small model may say "I put someone on it" and end its turn without the call. Here the same
//! model is asked once more, at the end of the talk it has just read: it calls `start_job` or writes a word
//! nobody sees. When there is no tool for the work, or the job cannot start, the voice takes its promise back (`say`). It runs when
//! all sound of the answer is made and stops while something is recorded, so neither the voice nor the
//! recognition waits for it. Nobody sees it unless a job starts or a promise is taken back. Once for each turn
//! of the user, never after a turn that nobody asked for or an answer that ends with a question. After a
//! recording their words cancel it; after a cough or an echo it goes on.
use super::{access::refresh, aside, hands, hub::chat_log, models::Models, say::Refused, warm, work::Desk};
use crate::{
    handlers::chat::ingest_events::add_late_step,
    voice::{board::board, leases::Lease, policy, session::Owner},
};
use cluaiz_cep::Call;
use cluaiz_core::prompts;
use serde_json::Value;
use std::{sync::{atomic::{AtomicU8, Ordering}, Arc}, time::Duration};
use tokio::sync::oneshot;
/// Room for the calls of a few jobs
const TOKENS: usize = 600;
/// Jobs that one check may start
const JOBS: usize = 4;

const LOOK: Duration = Duration::from_millis(25);
/// A recording that was announced and does not come by then holds nothing
const SILENT: Duration = Duration::from_secs(3);

/// Where a check stands: it may start a job; something is recorded; the user went on
const RUNS: u8 = 0;
const HELD: u8 = 1;
const OVER: u8 = 2;
/// Says to a check what the user does
#[derive(Default)]
pub(super) struct Check(Option<Arc<AtomicU8>>);
impl Check {
    pub fn cancel(&mut self) {
        if let Some(stand) = self.0.take() {
            stand.store(OVER, Ordering::Release);
        }
    }
    fn change(&self, from: u8, to: u8) {
        if let Some(stand) = &self.0 {
            let _ = stand.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire);
        }
    }
    /// Something is recorded: nothing starts until it is known whether it was the user
    pub fn hold(&self) {
        self.change(RUNS, HELD);
    }
    /// It was nobody
    pub fn go_on(&self) {
        self.change(HELD, RUNS);
    }
    /// A new check; the one before is over
    pub fn begin(&mut self) -> Arc<AtomicU8> {
        self.cancel();
        self.0.insert(Arc::default()).clone()
    }
}
/// The turn that is looked at
pub(super) struct Turn {
    pub desk: Desk,
    pub call: Call,
    pub owner: Owner,
    pub lease: Lease,
    pub models: Models,
    /// What the user said, as the chat log has it
    pub question: String,
    pub stand: Arc<AtomicU8>,
    /// Closes when all sound of the answer is made: the check takes no computing time from it
    pub made: oneshot::Receiver<()>,
}
impl Turn {
    fn over(&self) -> bool {
        self.stand.load(Ordering::Acquire) == OVER
    }
    fn change(&self, from: u8, to: u8) {
        let _ = self.stand.compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire);
    }
    /// Something is recorded or read now, and nobody knows yet whether it was the user
    async fn unsure(&self) -> bool {
        if self.stand.load(Ordering::Acquire) != HELD {
            return false;
        }
        let mut lock = self.desk.hub.lock().await;
        // Without the call nobody can say more
        lock.as_mut().and_then(|pool| pool.worker(&self.owner, &self.lease).ok())
            .is_some_and(|(c, v)| c.hears() || v.turn.is_some() || v.quiet_since.elapsed() < SILENT)
    }
    /// Waits until it is clear, then tells whether the check still counts
    async fn may(&self) -> bool {
        while self.unsure().await {
            tokio::time::sleep(LOOK).await;
        }
        !self.over()
    }
    /// The log of the chat for a job that may start now. It is let go while it is unsure: a turn may need it
    async fn chat(&self) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        loop {
            if !self.may().await {
                return None;
            }
            let held = chat_log(&self.owner.chat).lock_owned().await;
            if !self.unsure().await {
                return (!self.over()).then_some(held);
            }
        }
    }
    /// Asked at the end of the talk itself: the model has read all before it for the answer
    async fn ask(&self) -> Option<Value> {
        refresh(&self.call, &self.owner, &policy::CALL).await.ok()?;
        let jobs = aside::running(&self.owner.chat).await;
        let words = prompts::render("voice.check", &[("jobs", &jobs)]);
        let mut req = warm::in_talk(&self.desk, &self.call, &self.owner, &self.models, words).await?;
        hands::give_back(&mut req)?;
        req.max_tokens = Some(TOKENS);
        aside::send(&self.desk, &self.call, req).await
    }
    pub async fn run(mut self) {
        let _ = (&mut self.made).await;
        let answer = loop {
            if !self.may().await {
                return;
            }
            self.change(HELD, RUNS);
            // The user may be talking now, and the recognition needs the machine too: after a noise it asks again
            let recorded = async {
                while self.stand.load(Ordering::Acquire) == RUNS {
                    tokio::time::sleep(LOOK).await;
                }
            };
            tokio::select! {
                answer = self.ask() => break answer,
                () = recorded => {}
            }
        };
        // Looked up before any starts: the tasks of one wish may be alike
        let mut wanted = starts(&answer.unwrap_or_default());
        let known = |given: &Value| given["task"].as_str().is_some_and(|task| board().does(&self.owner.chat, &self.question, task, &[]));
        wanted.retain(|given| !known(given));
        for given in wanted {
            // From here on the job starts, also when the user speaks now: the next turn then finds it as a call
            // of this one and does not start it again
            let Some(_held) = self.chat().await else { return };
            let done = hands::start(&self.desk, &self.call, &self.owner, &given).await;
            match done {
                Ok(started) => {
                    let (chat, question) = (self.owner.chat.clone(), self.question.clone());
                    let kept = tokio::task::spawn_blocking(move || add_late_step(&chat, &question, "start_job", &given, &started.to_string()));
                    let _ = kept.await;
                }
                // Also a wish that nobody here has a tool for
                Err(why) => return self.refuse(why.message).await,
            }
        }
    }
    /// The call says at its next quiet moment that nothing was started
    async fn refuse(&self, reason: String) {
        if let Some(Ok((_, v))) = self.desk.hub.lock().await.as_mut().map(|pool| pool.worker(&self.owner, &self.lease)) {
            v.refused = Some(Refused { reason, tries: 0 });
        }
    }
}
/// The answer ends with a question: the user decides next, and nothing starts before they have
pub(super) fn asks(answer: &str) -> bool {
    let mut end = answer.chars().rev().take_while(|c| !c.is_alphanumeric());
    end.any(|c| matches!(c, '?' | '？' | '؟' | '՞' | '፧'))
}
/// The jobs the model wants, each once. Anything that is no whole call starts nothing
fn starts(message: &Value) -> Vec<Value> {
    let mut jobs: Vec<Value> = Vec::new();
    for call in message["tool_calls"].as_array().into_iter().flatten().filter(|c| c["function"]["name"] == "start_job") {
        let given = match &call["function"]["arguments"] {
            Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            given => given.clone(),
        };
        let task = given["task"].as_str().unwrap_or_default().trim();
        if !task.is_empty() && !jobs.iter().any(|j| j["task"].as_str().is_some_and(|t| t.trim() == task)) {
            jobs.push(given);
        }
    }
    jobs.truncate(JOBS);
    jobs
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    #[test]
    fn after_a_question_the_user_decides() {
        for answer in ["Shall I look for one?", "क्या मैं ढूँढूँ? 🙂", "\"要我找吗？\"", "هل أبحث؟"] {
            assert!(super::asks(answer), "{answer}");
        }
        for answer in ["Someone is on it.", "Why? I will look it up.", "", "..."] {
            assert!(!super::asks(answer), "{answer}");
        }
    }
    use super::*;

    fn call(name: &str, arguments: Value) -> Value {
        json!({"function":{"name":name,"arguments":arguments}})
    }
    #[test]
    fn only_whole_calls_of_start_job_start_something() {
        assert!(starts(&Value::Null).is_empty(), "no answer, or cancelled");
        assert!(starts(&json!({"content":"start_job"})).is_empty());
        let task = json!({"task":"Find a train","title":"Train","agent_name":"Researcher"});
        let calls = json!({"tool_calls":[call("ask_first", json!({})), call("list_jobs", json!({})), call("start_job", json!("{ not whole")), call("start_job", json!({"task":" "})),
            call("start_job", json!(task.to_string())), call("start_job", task.clone()), call("stop_job", json!({"task_id":"t_1"}))]});
        assert_eq!(starts(&calls), [task]);
        let many: Vec<_> = (0..9).map(|n| call("start_job", json!({"task":format!("{n}")}))).collect();
        assert_eq!(starts(&json!({ "tool_calls": many })).len(), JOBS);
    }
    #[test]
    fn the_user_who_goes_on_cancels_the_check() {
        let mut check = Check::default();
        let first = check.begin();
        let second = check.begin();
        let at = |stand: &Arc<AtomicU8>| stand.load(Ordering::Acquire);
        assert_eq!((at(&first), at(&second)), (OVER, RUNS), "one at a time");
        check.cancel();
        check.cancel();
        assert_eq!(at(&second), OVER);
    }
    #[test]
    fn a_cough_holds_the_check_and_does_not_end_it() {
        let mut check = Check::default();
        let stand = check.begin();
        let at = || stand.load(Ordering::Acquire);
        check.hold();
        check.hold();
        assert_eq!(at(), HELD);
        check.go_on();
        assert_eq!(at(), RUNS);
        check.hold();
        check.cancel();
        check.go_on();
        assert_eq!(at(), OVER, "words of the user end it for good");
    }
}
