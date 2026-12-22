use super::*;
fn scope() -> TaskScope {
    TaskScope {
        organization: "one".into(),
        project: Some("p".into()),
        chat: "chat".into(),
    }
}
#[tokio::test]
async fn scoped_jobs_are_invisible_to_unscoped_reads_and_other_chats() {
    let store = Arc::new(TaskStore::new(2, 60000, 60000));
    let task = store
        .start_scoped(
            "principal",
            "work.start",
            Some(scope()),
            None,
            |handle| async move {
                handle.progress(Progress {
                    done: 1,
                    ..Default::default()
                });
                handle.event(json!({"private":true}));
                Ok(json!("answer"))
            },
        )
        .unwrap();
    let id = task["task_id"].as_str().unwrap();
    assert!(store.list("principal").is_empty());
    assert!(store.get("principal", id, None).is_err());
    assert!(store.result("principal", id, 0).await.is_err());
    assert!(store.cancel("principal", id).is_err());
    assert!(store.scoped_status("other", id, &scope()).is_err());
    for wrong in [
        TaskScope {
            project: None,
            ..scope()
        },
        TaskScope {
            organization: "other".into(),
            ..scope()
        },
        TaskScope {
            chat: "other".into(),
            ..scope()
        },
    ] {
        assert!(store.scoped_status("principal", id, &wrong).is_err());
        assert!(store
            .scoped_result("principal", id, Some(&wrong), 0)
            .await
            .is_err());
        assert!(store.scoped_cancel("principal", id, &wrong).is_err());
    }
    assert_eq!(
        store
            .scoped_result("principal", id, Some(&scope()), 1000)
            .await
            .unwrap(),
        json!("answer")
    );
    let status = store.scoped_status("principal", id, &scope()).unwrap();
    assert!(status.get("events").is_none());
    assert_eq!(status["progress"]["done"], 1);
    let page = crate::events::read_since(0, 1024);
    assert!(!serde_json::to_string(&page).unwrap().contains(id));
}
#[tokio::test]
async fn scoped_cancel_is_idempotent_and_uses_the_same_quota() {
    let store = Arc::new(TaskStore::new(1, 60000, 60000));
    let (started, ready) = tokio::sync::oneshot::channel();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let task = store
        .start_scoped(
            "p",
            "work.start",
            Some(scope()),
            None,
            |handle| async move {
                started.send(()).unwrap();
                while !handle.is_cancelled() {
                    tokio::task::yield_now().await;
                }
                handle.progress(Progress {
                    done: 99,
                    ..Default::default()
                });
                tx.send(()).unwrap();
                Ok(json!("late"))
            },
        )
        .unwrap();
    let id = task["task_id"].as_str().unwrap();
    assert!(store
        .start("p", "ordinary", None, |_| async { Ok(Value::Null) })
        .is_err());
    tokio::time::timeout(Duration::from_secs(1), ready)
        .await
        .unwrap()
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            store.scoped_cancel("p", id, &scope()).unwrap()["status"],
            "cancelled"
        );
    }
    tokio::time::timeout(Duration::from_secs(1), rx)
        .await
        .unwrap()
        .unwrap();
    assert!(store
        .scoped_status("p", id, &scope())
        .unwrap()
        .get("progress")
        .is_none());
    assert!(store
        .scoped_result("p", id, Some(&scope()), 0)
        .await
        .is_err());
}
#[tokio::test]
async fn scoped_deadlines_and_redaction() {
    let store = Arc::new(TaskStore::new(3, 60000, 60000));
    assert!(store
        .start_scoped("p", "work.start", Some(scope()), Some(0), |_| async {
            Ok(Value::Null)
        })
        .is_err());
    let (tx, rx) = tokio::sync::oneshot::channel();
    store
        .start_scoped("p", "work.start", Some(scope()), Some(50), |h| {
            tx.send(h.cancel_flag()).unwrap();
            std::future::pending()
        })
        .unwrap();
    let flag = rx.await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while !flag.load(Ordering::Acquire) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let view = store
        .start_scoped("p", "work.start", Some(scope()), None, |h| async move {
            h.progress(Progress {
                done: 2,
                unit: Some("private".into()),
                message: Some("private".into()),
                total: None,
            });
            Err(CepError::unavailable("private", "private"))
        })
        .unwrap();
    let id = view["task_id"].as_str().unwrap();
    assert!(store
        .scoped_result("p", id, Some(&scope()), 1000)
        .await
        .is_err());
    let status = store.scoped_status("p", id, &scope()).unwrap();
    assert_eq!(status["status"], "failed");
    assert!(!status.to_string().contains("private"));
}
#[tokio::test]
async fn unconfirmed_timeout_still_consumes_quota() {
    let store = Arc::new(TaskStore::new(1, 1000, 1000));
    let (release, blocked) = std::sync::mpsc::channel();
    let view = store
        .start_scoped(
            "p",
            "work.start",
            Some(scope()),
            None,
            move |_| async move {
                let _ = tokio::task::spawn_blocking(move || {
                    blocked.recv_timeout(Duration::from_secs(2))
                })
                .await;
                Ok(Value::Null)
            },
        )
        .unwrap();
    let id = view["task_id"].as_str().unwrap();
    assert!(store
        .scoped_result("p", id, Some(&scope()), 900)
        .await
        .is_err());
    let status = store.scoped_status("p", id, &scope()).unwrap();
    assert_eq!(status["status"], "failed");
    assert_eq!(status["stop_confirmed"], false);
    assert!(store
        .start("p", "ordinary", None, |_| async { Ok(Value::Null) })
        .is_err());
    release.send(()).unwrap();
}
