use super::{session_tests::call, work::Work};
use cluaiz_cep::TaskStore;
use serde_json::json;
use std::sync::Arc;
#[tokio::test]
async fn background_survives_interruption_and_three_turns() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let store = Arc::new(TaskStore::new(1, 60000, 60000));
    let mut jobs = Work::new(&s, store.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = jobs
        .submit(&s, &t, "one", [1; 32], move |h| async move {
            rx.await.unwrap();
            assert!(!h.is_cancelled());
            Ok(json!({"count":42}))
        })
        .unwrap();
    assert_eq!(
        jobs.submit(&s, &t, "one", [1; 32], |_| async { unreachable!() })
            .unwrap(),
        id
    );
    assert!(jobs
        .submit(&s, &t, "one", [2; 32], |_| async { unreachable!() })
        .is_err());
    assert!(s.interrupt(t.generation));
    assert!(s.resume(1));
    for _ in 0..3 {
        let next = s.begin(1).unwrap();
        assert_eq!(jobs.status(&s, &id).unwrap()["status"], "working");
        s.finish(&next);
    }
    assert!(jobs.cancel(&call(), &id).is_err());
    tx.send(()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while jobs.status(&s, &id).unwrap()["status"] == "working" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(jobs.take_idle(&s, &id, false).await.unwrap(), None);
    let speaking = s.begin(1).unwrap();
    s.playback_started(&speaking);
    assert_eq!(jobs.take_idle(&s, &id, true).await.unwrap(), None);
    s.finish(&speaking);
    assert_eq!(
        jobs.take_idle(&s, &id, true).await.unwrap().unwrap()["result"]["count"],
        42
    );
    assert_eq!(jobs.take_idle(&s, &id, true).await.unwrap(), None);
}
#[tokio::test]
async fn cancellation_waits_for_worker_return() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let mut jobs = Work::new(&s, Arc::new(TaskStore::new(1, 60000, 60000)));
    let (start, started) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let id = jobs
        .submit(&s, &t, "job", [1; 32], move |h| async move {
            start.send(()).unwrap();
            wait.await.unwrap();
            assert!(h.is_cancelled());
            Ok(json!("late"))
        })
        .unwrap();
    started.await.unwrap();
    s.finish(&t);
    assert_eq!(jobs.cancel(&s, &id).unwrap()["stop_confirmed"], false);
    assert!(jobs.take_idle(&s, &id, true).await.unwrap().is_none());
    release.send(()).unwrap();
    let event = tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            if let Some(v) = jobs.take_idle(&s, &id, true).await.unwrap() {
                break v;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(event["status"], "cancelled");
    assert_eq!(event["stop_confirmed"], true);
    assert!(event.get("result").is_none());
}
#[tokio::test]
async fn deadline_leaves_time_to_read_failure() {
    let mut s = call();
    let t = s.begin(1).unwrap();
    let mut jobs = Work::new(&s, Arc::new(TaskStore::new(1, 1000, 1000)));
    let id = jobs
        .submit(&s, &t, "job", [1; 32], |_| std::future::pending())
        .unwrap();
    s.finish(&t);
    let event = tokio::time::timeout(std::time::Duration::from_millis(900), async {
        loop {
            if let Some(v) = jobs.take_idle(&s, &id, true).await.unwrap() {
                break v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(event["status"], "failed");
    assert_eq!(event["stop_confirmed"], false);
}
#[tokio::test]
async fn receipt_can_be_cancelled_after_barge_in() {
    use super::call::{Call, Packet, Transcript};
    let mut c = Call::new(
        call().owner().clone(),
        Arc::new(TaskStore::new(1, 60000, 60000)),
    );
    let Packet::Transcribe(t, _) = c.input(1, 1, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(c.transcript(&t, "go", true, false), Transcript::Chat("go"));
    let (session, work) = c.work_for(&t).unwrap();
    let id = work
        .submit(session, &t, "a", [1; 32], |_| std::future::pending())
        .unwrap();
    assert!(c.interrupt(t.generation));
    assert!(c.work_for(&t).is_none());
    assert!(c.cancel_work("unknown").is_err());
    assert!(c.cancel_work(&id).is_ok());
}
