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
