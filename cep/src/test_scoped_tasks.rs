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
#[tokio::test]
async fn a_failed_scoped_job_keeps_the_reason_its_worker_named() {
    let store = Arc::new(TaskStore::new(8, 60000, 60000));
    let failed = |ttl, named: bool| {
        let work = move |h: TaskHandle| async move {
            if named {
                h.reason("busy");
                return Err(CepError::unavailable("private", "private"));
            }
            std::future::pending().await
        };
        let view = store.start_scoped("p", "work.start", Some(scope()), ttl, work).unwrap();
        view["task_id"].as_str().unwrap().to_owned()
    };
    for (id, reason) in [(failed(None, true), "busy"), (failed(Some(50), false), "deadline")] {
        let _ = store.scoped_result("p", &id, Some(&scope()), 1000).await;
        let view = store.scoped_status("p", &id, &scope()).unwrap();
        assert_eq!((view["status"].as_str(), view["reason"].as_str()), (Some("failed"), Some(reason)));
        assert!(!view.to_string().contains("private"));
    }
}
#[tokio::test]
async fn jobs_of_every_user_count_until_their_worker_returned() {
    let store = Arc::new(TaskStore::new(8, 60000, 60000));
    let (release, held) = tokio::sync::oneshot::channel::<()>();
    let mut ids = Vec::new();
    let mut held = Some(held);
    for user in ["a", "b"] {
        let wait = held.take();
        let view = store.start_scoped(user, "work.start", Some(scope()), None, |_| async move {
            if let Some(wait) = wait {
                let _ = wait.await;
            }
            Ok(Value::Null)
        });
        ids.push(view.unwrap()["task_id"].as_str().unwrap().to_owned());
    }
    store.start("a", "other.task", None, |_| std::future::pending()).unwrap();
    store.scoped_result("b", &ids[1], Some(&scope()), 1000).await.unwrap();
    assert_eq!(store.running("work.start"), 1);
    // A cancelled job still holds the model until its worker stopped
    store.scoped_cancel("a", &ids[0], &scope()).unwrap();
    assert_eq!(store.running("work.start"), 1);
    release.send(()).unwrap();
    while store.running("work.start") > 0 {
        tokio::task::yield_now().await;
    }
}
#[tokio::test]
async fn a_job_that_panics_fails_and_gives_its_place_back() {
    let store = Arc::new(TaskStore::new(1, 60000, 60000));
    let broken = |_| async {
        tokio::task::yield_now().await;
        if true {
            panic!("private");
        }
        Ok(Value::Null)
    };
    let id = |view: Value| view["task_id"].as_str().unwrap().to_owned();
    let job = id(store.start_scoped("p", "work.start", Some(scope()), None, broken).unwrap());
    let ended = store.scoped_result("p", &job, Some(&scope()), 1000).await.unwrap_err();
    assert_eq!(ended.kind(), Some("worker_failed"));
    let view = store.scoped_status("p", &job, &scope()).unwrap();
    assert_eq!((view["status"].as_str(), view["reason"].as_str(), &view["stop_confirmed"]), (Some("failed"), Some("worker_failed"), &json!(true)));
    assert!(!view.to_string().contains("private"));
    assert_eq!((store.running("work.start"), store.is_running(&job)), (0, false));
    // The same for an ordinary task: its reader learns that it ended, and the only place is free
    let task = id(store.start("p", "ordinary", None, broken).unwrap());
    assert_eq!(store.result("p", &task, 1000).await.unwrap_err().code, crate::error::INTERNAL_ERROR);
    assert_eq!(store.get("p", &task, None).unwrap()["status"], "failed");
    assert!(store.start("p", "ordinary", None, |_| async { Ok(Value::Null) }).is_ok());
}
#[tokio::test]
async fn a_cancelled_job_that_panics_stays_cancelled_and_has_stopped() {
    let store = Arc::new(TaskStore::new(1, 60000, 60000));
    let (started, begun) = tokio::sync::oneshot::channel();
    let (go, wait) = tokio::sync::oneshot::channel::<()>();
    let work = |_| async move {
        started.send(()).unwrap();
        let _ = wait.await;
        if true {
            panic!("private");
        }
        Ok(Value::Null)
    };
    let view = store.start_scoped("p", "work.start", Some(scope()), None, work).unwrap();
    let id = view["task_id"].as_str().unwrap();
    begun.await.unwrap();
    store.scoped_cancel("p", id, &scope()).unwrap();
    assert_eq!(store.running("work.start"), 1);
    go.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), async {
        while store.running("work.start") > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the job never gave its place back");
    assert_eq!(store.scoped_status("p", id, &scope()).unwrap()["status"], "cancelled");
}
/// Only a worker that never stops comes this far: its task expired and no reader can find it
#[tokio::test]
async fn an_expired_job_counts_nowhere() {
    let store = Arc::new(TaskStore::new(8, 60000, 60000));
    let stuck = store.start_scoped("p", "work.start", Some(scope()), Some(40), |_| std::future::pending()).unwrap();
    let id = stuck["task_id"].as_str().unwrap();
    assert_eq!((store.running("work.start"), store.is_running(id)), (1, true));
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!((store.running("work.start"), store.is_running(id)), (0, false));
}
