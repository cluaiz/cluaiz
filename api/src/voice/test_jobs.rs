use super::{jobs::*, policy::Room, requests::Requests, session::Owner, session_tests::call};
use cluaiz_cep::{CepError, TaskStore};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::sync::oneshot;
fn jobs(per_user: usize) -> (Jobs, Arc<TaskStore>) {
    let store = Arc::new(TaskStore::new(8, 60000, 60000));
    let recent = Requests::new(100, per_user, Duration::from_secs(60));
    (Jobs::new(store.clone(), recent), store)
}
fn room(slots: u32) -> Room {
    Room { slots, model: Some("llm".into()), in_use: vec!["llm".into()], per_user: 8, session: uuid::Uuid::new_v4().to_string() }
}
const TIME: Duration = Duration::from_secs(60);
fn ask<'a>(owner: &'a Owner, id: &'a str) -> Request<'a> {
    Request { owner, id, digest: [1; 32] }
}
fn id(view: &Value) -> String {
    view["task_id"].as_str().unwrap().to_owned()
}
async fn ended(store: &TaskStore, o: &Owner, task: &str) -> Value {
    loop {
        let view = answer(store, o, task).await.unwrap();
        if view["status"] != "working" && view["stop_confirmed"] == true {
            return view;
        }
        tokio::task::yield_now().await;
    }
}
#[tokio::test]
async fn jobs_of_all_users_leave_one_slot_to_the_call() {
    let (mut j, store) = jobs(8);
    let a = call().owner().clone();
    let mut b = a.clone();
    b.principal = "b".into();
    let (stop, wait) = oneshot::channel::<()>();
    let hold = |_| async move {
        let _ = wait.await;
        Ok(json!("done"))
    };
    let first = id(&j.start(&ask(&a, "1"), room(2), TIME, hold).unwrap());
    for user in [&a, &b] {
        let refused = j.start(&ask(user, "2"), room(2), TIME, |_| async { Ok(Value::Null) }).unwrap_err();
        assert_eq!(refused.kind(), Some("slots_busy"));
    }
    assert!(j.start(&ask(&b, "3"), room(3), TIME, |_| async { Ok(Value::Null) }).is_ok());
    stop.send(()).unwrap();
    assert_eq!(ended(&store, &a, &first).await["result"], "done");
    while store.running(METHOD) > 0 {
        tokio::task::yield_now().await;
    }
    assert!(j.start(&ask(&a, "2"), room(2), TIME, |_| async { Ok(Value::Null) }).is_ok());
}
#[tokio::test]
async fn ended_jobs_make_room_and_a_running_one_is_never_forgotten() {
    let (mut j, store) = jobs(2);
    let o = call().owner().clone();
    let running = j.start(&ask(&o, "long"), room(9), TIME, |_| std::future::pending()).unwrap();
    for n in 0..5 {
        let key = n.to_string();
        assert!(j.repeated(&ask(&o, &key)).unwrap().is_none());
        let view = j.start(&ask(&o, &key), room(9), TIME, |_| async { Ok(json!(1)) }).unwrap();
        ended(&store, &o, &id(&view)).await;
        assert_eq!(j.repeated(&ask(&o, &key)).unwrap(), Some(view));
    }
    assert_eq!(j.repeated(&ask(&o, "long")).unwrap(), Some(running));
    let changed = Request { digest: [2; 32], ..ask(&o, "long") };
    assert_eq!(j.repeated(&changed).unwrap_err().kind(), Some("request_conflict"));
    let mut other_chat = o.clone();
    other_chat.chat = "other".into();
    assert_eq!(j.repeated(&ask(&other_chat, "long")).unwrap_err().kind(), Some("task_not_found"));
}
#[tokio::test]
async fn a_failed_job_names_a_known_reason_and_no_details() {
    let (mut j, store) = jobs(8);
    let o = call().owner().clone();
    for (kind, reason) in [("busy", "busy"), ("C:/private", "worker_failed")] {
        let work = move |_| async move { Err(CepError::unavailable(kind, "C:/private")) };
        let task = id(&j.start(&ask(&o, kind), room(9), TIME, work).unwrap());
        let view = ended(&store, &o, &task).await;
        assert_eq!((view["status"].as_str(), view["reason"].as_str()), (Some("failed"), Some(reason)));
        assert!(!view.to_string().contains("private"));
    }
}
#[tokio::test]
async fn a_cancelled_job_is_confirmed_only_after_its_worker_stopped() {
    let (mut j, store) = jobs(8);
    let o = call().owner().clone();
    let (started, begun) = oneshot::channel();
    let (release, wait) = oneshot::channel::<()>();
    let work = |h: cluaiz_cep::TaskHandle| async move {
        started.send(()).unwrap();
        wait.await.unwrap();
        assert!(h.is_cancelled());
        Ok(json!("late"))
    };
    let task = id(&j.start(&ask(&o, "1"), room(2), TIME, work).unwrap());
    begun.await.unwrap();
    for _ in 0..2 {
        assert_eq!(cancel(&store, &o, &task).unwrap()["stop_confirmed"], false);
    }
    assert!(j.start(&ask(&o, "2"), room(2), TIME, |_| async { Ok(Value::Null) }).is_err());
    release.send(()).unwrap();
    let view = ended(&store, &o, &task).await;
    assert_eq!((view["status"].as_str(), view.get("result")), (Some("cancelled"), None));
}
#[tokio::test]
async fn a_call_keeps_the_model_of_the_running_jobs() {
    let (mut j, store) = jobs(8);
    let o = call().owner().clone();
    let refused = |j: &mut Jobs, model: &str| j.admit_call(model).err().and_then(|e| e.kind().map(str::to_owned));
    assert_eq!(refused(&mut j, "big"), None);
    let (stop, wait) = oneshot::channel::<()>();
    let hold = |_| async move {
        let _ = wait.await;
        Ok(Value::Null)
    };
    let task = id(&j.start(&ask(&o, "1"), room(3), TIME, hold).unwrap());
    assert_eq!((refused(&mut j, "llm"), refused(&mut j, "big").as_deref()), (None, Some("other_model")));
    // A cancelled job holds its model until its worker has stopped
    cancel(&store, &o, &task).unwrap();
    assert_eq!(refused(&mut j, "big").as_deref(), Some("other_model"));
    stop.send(()).unwrap();
    while store.running(METHOD) > 0 {
        tokio::task::yield_now().await;
    }
    assert_eq!(refused(&mut j, "big"), None);
}
#[tokio::test]
async fn an_expired_job_holds_neither_the_model_nor_a_place() {
    let store = Arc::new(TaskStore::new(8, 40, 40));
    let mut j = Jobs::new(store, Requests::new(1, 1, Duration::from_secs(60)));
    let o = call().owner().clone();
    j.start(&ask(&o, "1"), room(2), TIME, |_| std::future::pending()).unwrap();
    // The store keeps no task longer than its own limit, here 40 ms
    assert_eq!(j.admit_call("big").unwrap_err().kind(), Some("other_model"));
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(j.admit_call("big").is_ok());
    // The only place for a remembered request is free again, and the old one is no longer answered
    assert!(j.repeated(&ask(&o, "2")).unwrap().is_none());
    j.start(&ask(&o, "2"), room(2), TIME, |_| async { Ok(Value::Null) }).unwrap();
}
#[tokio::test]
async fn jobs_on_a_provider_model_run_together_up_to_the_limit_of_their_user() {
    let (mut j, _store) = jobs(8);
    let o = call().owner().clone();
    let cloud = || Room { slots: 1, model: None, in_use: vec!["llm".into()], per_user: 3, session: uuid::Uuid::new_v4().to_string() };
    for id in ["1", "2", "3"] {
        j.start(&ask(&o, id), cloud(), TIME, |_| std::future::pending()).unwrap();
    }
    let refused = j.start(&ask(&o, "4"), cloud(), TIME, |_| async { Ok(Value::Null) }).unwrap_err();
    assert_eq!(refused.kind(), Some("job_limit"));
    let mut other = o.clone();
    other.principal = "b".into();
    assert!(j.start(&ask(&other, "1"), cloud(), TIME, |_| async { Ok(Value::Null) }).is_ok());
    // They hold no model of this machine
    assert!(j.admit_call("big").is_ok());
}
/// Two jobs of one agent run one after the other, so the second one takes no slot. It counts for its user
#[tokio::test]
async fn a_job_behind_another_one_of_its_agent_needs_no_slot_of_its_own() {
    let (mut j, _store) = jobs(8);
    let o = call().owner().clone();
    let of = |agent: &str| Room { per_user: 3, session: agent.into(), ..room(2) };
    let mut start = |id: &str, agent: &str| j.start(&ask(&o, id), of(agent), TIME, |_| std::future::pending()).map_err(|e| e.kind().unwrap().to_owned());
    assert!(start("1", "a").is_ok());
    assert_eq!(start("2", "b").unwrap_err(), "slots_busy");
    assert!(start("2", "a").is_ok() && start("3", "a").is_ok());
    assert_eq!(start("4", "a").unwrap_err(), "job_limit");
}
#[tokio::test]
async fn two_jobs_never_ask_for_two_installed_models() {
    let (mut j, _store) = jobs(8);
    let o = call().owner().clone();
    let on = |model: &str| Room { slots: 4, model: Some(model.into()), in_use: Vec::new(), per_user: 8, session: uuid::Uuid::new_v4().to_string() };
    j.start(&ask(&o, "1"), on("a"), TIME, |_| std::future::pending()).unwrap();
    let refused = j.start(&ask(&o, "2"), on("b"), TIME, |_| async { Ok(Value::Null) }).unwrap_err();
    assert_eq!(refused.kind(), Some("other_model"));
    assert!(j.start(&ask(&o, "3"), on("a"), TIME, |_| async { Ok(Value::Null) }).is_ok());
}
