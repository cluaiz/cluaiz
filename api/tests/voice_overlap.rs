//! Wall-clock control-path acceptance. This exercises task scheduling without model inference.
use cluaiz_api::voice::{
    call::{Call, Packet, Transcript},
    leases::Calls,
    session::{Owner, Turn},
};
use cluaiz_cep::TaskStore;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};
fn confirmed(c: &mut Call, seq: u64, text: &str) -> Turn {
    let Packet::Transcribe(t, _) = c.input(1, seq, &[1, 0], true).unwrap() else {
        panic!()
    };
    assert_eq!(c.transcript(&t, text, true, false), Transcript::Chat(text));
    t
}
#[tokio::test]
async fn three_followups_during_one_minute_of_background_work() {
    let o = Owner {
        principal: "tester".into(),
        organization: "org".into(),
        project: None,
        chat: "room".into(),
    };
    let mut calls = Calls::new(
        Arc::new(TaskStore::new(1, 180000, 180000)),
        1,
        1,
        Duration::from_secs(45),
    )
    .unwrap();
    let lease = calls.start(o.clone(), "call", [0; 32]).unwrap();
    let c = calls.access(&o, &lease).unwrap();
    let t = confirmed(c, 1, "start");
    let (s, w) = c.work_for(&t).unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let id = w
        .submit(s, &t, "job", [1; 32], move |h| async move {
            tx.send(Instant::now()).unwrap();
            sleep(Duration::from_secs(60)).await;
            assert!(!h.is_cancelled());
            Ok(serde_json::json!({"rows":7}))
        })
        .unwrap();
    let start = rx.await.unwrap();
    assert!(c.interrupt(t.generation));
    for (index, text) in ["كيف؟", "続きは？", "E agora?"].into_iter().enumerate() {
        sleep(Duration::from_secs(15)).await;
        let c = calls.access(&o, &lease).unwrap();
        let next = confirmed(c, 2 + index as u64, text);
        assert_eq!(c.status(&id).unwrap()["status"], "working");
        c.start_audio(&next, 16000).unwrap();
        let part = c.queue(&next, &[1, 2], true).unwrap();
        assert!(c.played(&next, part, 2, true).unwrap());
        assert!(c.idle(&id, true).await.unwrap().is_none());
        println!(
            "turn {} accepted at {:?}, task working",
            next.number,
            start.elapsed()
        );
    }
    timeout(Duration::from_secs(30), async {
        loop {
            let c = calls.access(&o, &lease).unwrap();
            if let Some(v) = c.idle(&id, true).await.unwrap() {
                assert_eq!(v["result"]["rows"], 7);
                assert!(c.idle(&id, true).await.unwrap().is_none());
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert!(start.elapsed() >= Duration::from_secs(60));
    println!("one terminal result at {:?}", start.elapsed());
}
