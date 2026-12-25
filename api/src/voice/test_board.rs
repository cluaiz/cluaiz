use super::{
    board::*,
    call::{Call, Packet, Transcript},
    jobs::{answer, cancel, Jobs, Request},
    policy::Room,
    requests::Requests,
    session::Owner,
    session_tests::call,
};
use cluaiz_agents::memory::{Event, EventStore, JsonlStore, NewEvent};
use cluaiz_cep::{TaskHandle, TaskStore};
use serde_json::{json, Value};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::sync::oneshot;
fn job(task: &str) -> Job {
    Job {
        owner: call().owner().clone(),
        task: task.into(),
        title: "Prices".into(),
        agent: task.into(),
        agent_name: "Researcher".into(),
        user: "user".into(),
        with: "web-search".into(),
        session: format!("chat/agents/{task}"),
        model: "cloud/one".into(),
        message: "Compare the prices".into(),
    }
}
/// The events as the log of the chat gives them back
fn logged(events: Vec<NewEvent>) -> Vec<Event> {
    let dir = tempfile::tempdir().unwrap();
    let store = JsonlStore::new(dir.path().to_path_buf());
    store.append("chat", events).unwrap();
    store.read("chat").unwrap().events
}
fn status(list: &[Value]) -> Vec<(&str, &str)> {
    list.iter().map(|j| (j["task_id"].as_str().unwrap(), j["status"].as_str().unwrap())).collect()
}
#[test]
fn work_that_goes_on_is_known_again() {
    let mut b = Board::default();
    b.start(Job { title: "Fastest train".into(), message: "Find the fastest train from Delhi to Jaipur".into(), ..job("t_1") });
    let same = "Find the fastest train from Delhi to Jaipur and tell the travel time";
    assert!(b.does("chat", "How long will it take, how far are they?", same, &[]));
    assert!(b.does("chat", "अभी तक क्या मिला है?", same, &[]));
    // The user names something new, or the work is another one
    assert!(!b.does("chat", "And the same for Mumbai, please.", "Find the fastest train from Delhi to Mumbai", &[]));
    assert!(!b.does("chat", "रसोई के लिए एक सूची बना दो", "Write a shopping list for the kitchen", &[]));
    assert!(!b.does("other", "Did it find anything?", same, &[]) && !b.does("chat", "Did it?", "", &[]));
    // A job of the same wish does not count
    assert!(!b.does("chat", "How far are they?", same, &["t_1".to_owned()]));
    b.end("t_1", End::Stopped);
    assert!(!b.does("chat", "Try it again", same, &[]), "ended work may start again");
}
#[test]
fn a_job_tells_its_steps_its_approval_and_its_one_end() {
    let mut b = Board::default();
    let (started, _) = b.start(job("t_1"));
    let (kind, data) = started.unwrap();
    assert_eq!((kind, &data["text"], &data["agent"]), ("job.started", &json!("Compare the prices"), &json!("t_1")));
    assert_eq!(data["agent_name"], "Researcher");
    let (_, step) = b.step("t_1", "web-search", "price of rice").unwrap();
    assert_eq!((&step["tool"], &step["step"], &step["text"]), (&json!("web-search"), &json!(1), &json!("price of rice")));
    let ask = json!({"request_id":"a_1","tool_name":"terminal","category":"plugin","capabilities":["x"],"parameters":{"c":1},"timeout_seconds":120});
    let (kind, asks) = b.asks("t_1", &ask).unwrap();
    assert_eq!((kind, &asks["approval_id"], &asks["tool"]), ("job.approval", &json!("a_1"), &json!("terminal")));
    assert_eq!(b.waits_for("t_1").as_deref(), Some("a_1"));
    assert_eq!(b.listed("chat", &[])[0]["status"], "input_required");
    assert_eq!(b.answered("t_1", Some("No")).unwrap().1["approved"], false);
    assert!(b.answered("t_1", None).is_none(), "an approval is answered once");
    let (kind, done, _) = b.end("t_1", End::Done("Rice is cheaper".into())).unwrap();
    assert_eq!((kind, &done["text"]), ("job.done", &json!("Rice is cheaper")));
    assert!(b.end("t_1", End::Stopped).is_none() && b.step("t_1", "x", "").is_none());
    assert_eq!(b.listed("chat", &[])[0]["result"], "Rice is cheaper");
    assert!(b.listed("other", &[]).is_empty());
}
#[test]
fn a_running_job_shows_what_it_wrote_until_now() {
    let mut b = Board::default();
    b.start(job("t_1"));
    b.step("t_1", "fetch", "example.com");
    b.stepped("t_1", "completed");
    b.wrote("t_1", "So ");
    b.wrote("t_1", "far");
    let live = b.live("chat/agents/t_1").unwrap();
    assert_eq!((&live["text"], &live["running"]), (&json!("So far"), &json!(true)));
    assert_eq!(live["steps"], json!([{"tool":"fetch","text":"example.com","status":"completed"}]));
    assert!(b.busy("chat/agents/t_1"));
    b.end("t_1", End::Failed("deadline"));
    assert!(b.live("chat/agents/t_1").is_none() && !b.busy("chat/agents/t_1"));
}
#[test]
fn the_list_is_complete_after_a_restart() {
    let mut b = Board::default();
    let first = b.start(job("t_1")).1;
    let end = b.end("t_1", End::Done("All of it".into())).unwrap().2;
    std::thread::sleep(std::time::Duration::from_millis(3));
    let lost = b.start(job("t_2")).1;
    let list = Board::default().listed("chat", &logged(vec![first, end, lost]));
    assert_eq!(status(&list), [("t_2", "failed"), ("t_1", "completed")]);
    assert_eq!((&list[0]["reason"], &list[1]["result"]), (&json!("engine_restarted"), &json!("All of it")));
    assert_eq!((&list[1]["title"], &list[1]["agent_name"]), (&json!("Prices"), &json!("Researcher")));
}
#[test]
fn an_agent_belongs_to_one_user_in_one_chat() {
    let mut b = Board::default();
    let first = b.start(job("t_1")).1;
    b.end("t_1", End::Stopped);
    b.start(job("t_2"));
    let log = logged(vec![first]);
    let mut mine = b.agents("chat", "user", &log);
    mine.sort_by(|a, b| a.agent.cmp(&b.agent));
    let seen: Vec<_> = mine.iter().map(|k| (k.agent.as_str(), k.mine, k.busy)).collect();
    assert_eq!(seen, [("t_1", true, false), ("t_2", true, true)]);
    assert!(b.agents("chat", "other", &log).iter().all(|k| !k.mine));
    // Another chat has its own log, and no job of this one
    assert!(b.agents("another", "user", &[]).is_empty());
}
#[test]
fn a_short_text_is_one_line() {
    assert_eq!(short(" a\n b "), "a b");
    assert_eq!(short(&"क".repeat(500)).chars().count(), 161);
}
/// A job as `work.start` runs it: the board knows it before `start` returns, and its end is on the board
/// when its work is over
struct Place {
    jobs: Jobs,
    store: Arc<TaskStore>,
    owner: Owner,
}
impl Place {
    fn new(kept: u64) -> Self {
        let store = Arc::new(TaskStore::new(8, kept, kept));
        let recent = Requests::new(8, 8, Duration::from_secs(60));
        Self { jobs: Jobs::new(store.clone(), recent), store, owner: call().owner().clone() }
    }
    fn start(&mut self, work: impl Future<Output = Value> + Send + 'static) -> String {
        let room = Room { slots: 1, model: None, in_use: Vec::new(), per_user: 4, session: "chat/agents/one".into() };
        let request = Request { owner: &self.owner, id: "one", digest: [1; 32] };
        let run = |handle: TaskHandle| {
            board().start(job(handle.id()));
            let held = Held(handle.id().to_owned());
            async move {
                let answer = work.await;
                board().end(&held.0, End::Done(answer.to_string()));
                Ok(answer)
            }
        };
        let view = self.jobs.start(&request, room, Duration::from_secs(60), run).unwrap();
        view["task_id"].as_str().unwrap().to_owned()
    }
    async fn over(&self, task: &str) -> Value {
        let wait = async {
            loop {
                let view = answer(&self.store, &self.owner, task).await.unwrap();
                if view["status"] != "working" {
                    break view;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(Duration::from_millis(900), wait).await.unwrap()
    }
}
fn seen(task: &str) -> Status {
    board().job(task).unwrap().1
}
#[tokio::test]
async fn a_job_survives_an_interruption_and_three_turns() {
    let (mut p, mut s) = (Place::new(60000), call());
    let (finish, wait) = oneshot::channel::<()>();
    let turn = s.begin(1).unwrap();
    let task = p.start(async move {
        wait.await.unwrap();
        json!(42)
    });
    assert!(s.interrupt(turn.generation) && s.resume(1));
    for _ in 0..3 {
        let next = s.begin(1).unwrap();
        assert_eq!((seen(&task), &answer(&p.store, &p.owner, &task).await.unwrap()["status"]), (Status::Working, &json!("working")));
        s.finish(&next);
    }
    finish.send(()).unwrap();
    assert_eq!(p.over(&task).await["result"], 42);
    assert_eq!(seen(&task), Status::Completed);
}
#[tokio::test]
async fn a_stop_shows_at_once_and_is_confirmed_when_the_worker_has_returned() {
    let mut p = Place::new(60000);
    let (release, wait) = oneshot::channel::<()>();
    let (begun, started) = oneshot::channel::<()>();
    let task = p.start(async move {
        begun.send(()).unwrap();
        wait.await.unwrap();
        json!("late")
    });
    started.await.unwrap();
    assert_eq!(cancel(&p.store, &p.owner, &task).unwrap()["stop_confirmed"], false);
    assert!(board().end(&task, End::Stopped).is_some());
    assert!(p.store.is_running(&task) && seen(&task) == Status::Cancelled);
    release.send(()).unwrap();
    while p.store.is_running(&task) {
        tokio::task::yield_now().await;
    }
    let view = p.over(&task).await;
    assert_eq!((&view["status"], &view["stop_confirmed"], view.get("result")), (&json!("cancelled"), &json!(true), None));
    // The late answer of the worker does not change what was told
    assert_eq!(seen(&task), Status::Cancelled);
}
#[tokio::test]
async fn a_deadline_leaves_time_to_read_the_failure() {
    let mut p = Place::new(1000);
    let task = p.start(std::future::pending());
    let view = p.over(&task).await;
    assert_eq!((&view["status"], &view["reason"]), (&json!("failed"), &json!("deadline")));
    while seen(&task) == Status::Working {
        tokio::task::yield_now().await;
    }
    let list = board().listed("chat", &[]);
    let mine = list.iter().find(|j| j["task_id"] == json!(task)).unwrap();
    assert_eq!((&mine["status"], &mine["reason"]), (&json!("failed"), &json!("deadline")));
}
#[tokio::test]
async fn a_job_can_be_stopped_after_the_user_talked_over_the_answer() {
    let mut p = Place::new(60000);
    let mut c = Call::new(p.owner.clone(), p.store.clone());
    let Packet::Transcribe(turn, _) = c.input(1, 1, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(c.transcript(&turn, "go", true, false), Transcript::Chat("go"));
    let task = p.start(std::future::pending());
    assert!(c.interrupt(turn.generation));
    assert!(cancel(&p.store, &p.owner, "unknown").is_err());
    assert!(cancel(&p.store, &p.owner, &task).is_ok());
    assert!(board().end(&task, End::Stopped).is_some() && seen(&task) == Status::Cancelled);
}
