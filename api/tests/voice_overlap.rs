//! A call goes on while a background job runs: the same `Calls` and `Jobs` that `voice.*` and
//! `work.*` use, without a model. The job ends when the test says so.
use cluaiz_api::voice::{
    jobs::{answer, Jobs, Request},
    call::{Call, Packet, Transcript},
    leases::Calls,
    policy::Room,
    requests::Requests,
    session::{Owner, Turn},
};
use cluaiz_cep::TaskStore;
use serde_json::json;
use std::{sync::Arc, time::Duration};
fn confirmed(c: &mut Call, seq: u64, text: &str) -> Turn {
    let Packet::Transcribe(t, _) = c.input(1, seq, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(c.transcript(&t, text, true, false), Transcript::Chat(text));
    t
}
#[tokio::test]
async fn three_followups_and_an_interruption_during_one_job() {
    let o = Owner {
        principal: "tester".into(),
        organization: "org".into(),
        project: None,
        chat: "room".into(),
    };
    let store = Arc::new(TaskStore::new(8, 60000, 60000));
    let mut jobs = Jobs::new(store.clone(), Requests::new(8, 8, Duration::from_secs(60)));
    let mut calls = Calls::new(store.clone(), 1, 1, Duration::from_secs(45)).unwrap();
    let lease = calls.start(o.clone(), "call", [0; 32]).unwrap();
    let room = Room { slots: 2, model: Some("llm".into()), in_use: vec!["llm".into()], per_user: 4, session: "room/agents/one".into() };
    let request = Request { owner: &o, id: "job", digest: [1; 32] };
    let (finish, wait) = tokio::sync::oneshot::channel::<()>();
    assert!(jobs.repeated(&request).unwrap().is_none());
    let job = jobs
        .start(&request, room, Duration::from_secs(30), |h| async move {
            wait.await.unwrap();
            assert!(!h.is_cancelled());
            Ok(json!({"rows":7}))
        })
        .unwrap();
    let id = job["task_id"].as_str().unwrap().to_owned();
    let c = calls.access(&o, &lease).unwrap();
    let t = confirmed(c, 1, "start");
    assert!(c.interrupt(t.generation));
    for (index, text) in ["كيف؟", "続きは？", "E agora?"].into_iter().enumerate() {
        let c = calls.access(&o, &lease).unwrap();
        let next = confirmed(c, 2 + index as u64, text);
        assert_eq!(answer(&store, &o, &id).await.unwrap()["status"], "working");
        c.start_audio(&next, 16000).unwrap();
        let part = c.queue(&next, &[1, 2], true).unwrap();
        assert!(c.played(&next, part, 2, true).unwrap());
    }
    assert_eq!(jobs.repeated(&request).unwrap(), Some(job));
    finish.send(()).unwrap();
    let view = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let view = answer(&store, &o, &id).await.unwrap();
            if view["status"] != "working" {
                break view;
            }
            tokio::task::yield_now().await;
        }
    });
    let view = view.await.unwrap();
    assert_eq!((view["status"].as_str(), &view["result"]["rows"]), (Some("completed"), &json!(7)));
    assert!(calls.access(&o, &lease).is_ok());
}
