//! Regression tests for the existing outbox record path and reopened handles.
use super::*;
use super::tests::{Flaky, message};
use crate::memory::backends::{Generic, tests::RamBackend};
use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn test_outbox_instances_share_queue_locks() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-shared-{}", uuid::Uuid::new_v4().simple()));
        let remote: Arc<dyn EventStore> = Arc::new(Generic::new(RamBackend::default()));
        let a = Arc::new(Outbox::new(remote.clone(), dir.clone()));
        let b = Arc::new(Outbox::new(remote.clone(), dir.clone()));
        let writers: Vec<_> = [a.clone(), b.clone()].into_iter().enumerate().map(|(writer, queue)| std::thread::spawn(move || -> Result<()> {
            for index in 0..8 { queue.append("s", vec![message(&format!("{writer}/{index}"))])?; }
            queue.flush()
        })).collect();
        for writer in writers { writer.join().map_err(|_| anyhow::anyhow!("writer panicked"))??; }
        assert_eq!(remote.read("s")?.events.len(), 16);
        drop(a);
        b.append("s", vec![message("after reopen")])?;
        b.flush()?;
        assert_eq!(remote.read("s")?.events.len(), 17);
        drop(b);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_record_sequence_survives_metadata_failure() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-record-metadata-{}", uuid::Uuid::new_v4().simple()));
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, resumed) = std::sync::mpsc::channel();
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(Some((entered, resumed))) });
        let queue = Arc::new(Outbox::new(remote, dir.clone()));
        let seq = queue.shared.session_dir(RECORDS).join("seq");
        std::fs::create_dir_all(&seq)?;
        assert!(queue.put_record("note", "n", "org", "first").is_err());
        let sender = queue.clone();
        let worker = std::thread::spawn(move || sender.flush());
        waiting.recv_timeout(Duration::from_secs(3))?;
        std::fs::remove_dir(seq)?;
        let queued = queue.put_record("note", "n", "org", "second");
        release.send(())?;
        worker.join().map_err(|_| anyhow::anyhow!("sender panicked"))??;
        queued?;
        queue.flush()?;
        assert_eq!(queue.record("note", "n")?.as_deref(), Some("second"));
        drop(queue);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_record_queue_reopens_when_session_metadata_is_unreadable() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-record-session-metadata-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(None) });
        let old = Outbox::new(remote.clone(), dir.clone());
        let shared = old.shared.clone();
        let guard = shared.queue.sender.lock().map_err(|_| anyhow::anyhow!("sender lock poisoned"))?;
        std::fs::create_dir_all(shared.session_dir(RECORDS).join("session"))?;
        assert!(old.put_record("note", "n", "org", "durable body").is_err());
        drop(old);
        let reopened = Outbox::new(remote, dir.clone());
        drop(guard);
        reopened.flush()?;
        assert_eq!(reopened.record("note", "n")?.as_deref(), Some("durable body"));
        drop(reopened);
        drop(shared);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_record_enqueue_and_reopen_during_blocked_send() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-record-blocked-{}", uuid::Uuid::new_v4().simple()));
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, resumed) = std::sync::mpsc::channel();
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(false), pause_put: Mutex::new(Some((entered, resumed))) });
        let queue = Outbox::new(remote.clone(), dir.clone());
        queue.put_record("note", "n", "org", "old")?;
        waiting.recv_timeout(Duration::from_secs(3))?;
        // Drop is non-blocking; both generations share the directory's sender and write locks.
        drop(queue);
        let queue = Arc::new(Outbox::new(remote.clone(), dir.clone()));
        let writer = queue.clone();
        let (done, queued) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || { let result = writer.delete_record("note", "n"); let _ = done.send(result); });
        let enqueue = queued.recv_timeout(Duration::from_secs(2));
        release.send(())?;
        thread.join().map_err(|_| anyhow::anyhow!("writer panicked"))?;
        enqueue??;
        queue.flush()?;
        assert_eq!(queue.record("note", "n")?, None);
        drop(queue);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_record_queue_is_not_a_public_session() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-record-private-{}", uuid::Uuid::new_v4().simple()));
        let queue = Outbox::new(Arc::new(Generic::new(RamBackend::default())), dir.clone());
        queue.put_record("note", "n", "org", "private")?;
        for alias in [RECORDS, "_RECORD_OPERATIONS", "_Record_Operations"] {
            assert!(queue.append(alias, vec![message("poison")]).is_err());
            assert!(queue.last_seq(alias).is_err());
            assert!(queue.read_page(alias, None, 10).is_err());
            assert!(queue.delete_session(alias).is_err());
        }
        assert!(queue.append(RECORDS, vec![message("poison")]).is_err());
        assert!(queue.put_events(RECORDS, vec![]).is_err());
        assert!(queue.last_seq(RECORDS).is_err());
        assert!(queue.read(RECORDS).is_err());
        assert!(queue.read_shared(RECORDS).is_err());
        assert!(queue.read_page(RECORDS, None, 10).is_err());
        assert!(queue.header(RECORDS).is_err());
        assert!(queue.set_header(RECORDS, HeaderChange::default()).is_err());
        assert!(queue.put_header(&SessionHeader { id: RECORDS.into(), ..Default::default() }).is_err());
        assert!(queue.delete_session(RECORDS).is_err());
        assert!(queue.sync(RECORDS).is_err());
        queue.flush()?;
        assert_eq!(queue.record("note", "n")?.as_deref(), Some("private"));
        assert!(queue.list_sessions(&SessionFilter::default())?.is_empty());
        drop(queue);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_record_outbox_down_reopen_order_and_large_body() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-record-outbox-{}", uuid::Uuid::new_v4().simple()));
        let remote = Arc::new(Flaky { inner: Generic::new(RamBackend::default()), down: AtomicBool::new(true), pause_put: Mutex::new(None) });
        let connected = remote.clone();
        let lazy: Arc<dyn EventStore> = Arc::new(crate::memory::backends::lazy::Lazy::new(
            "test-records", Duration::ZERO, Box::new(move || Ok(connected.clone()))));
        let queue = Outbox::new(lazy.clone(), dir.clone()).with_down_for(Duration::ZERO);
        let big = "record-text-☂".repeat(2000);
        queue.put_record("note", "n", "org", "first")?;
        queue.delete_record("note", "n")?;
        queue.put_record("note", "n", "org", &big)?;
        queue.put_record("agent", "n", "org", "other kind")?;
        assert!(queue.flush().is_err());
        assert!(queue.record("note", "n").is_err());
        assert_eq!(queue.status().queued_events, 4);
        assert!(dir.join(crate::memory::session_stem(RECORDS)).join("pending.jsonl").is_file());
        assert!(!dir.join("blobs").exists());
        drop(queue);
        let queue = Outbox::new(lazy, dir.clone()).with_down_for(Duration::ZERO);
        remote.down.store(false, Ordering::SeqCst);
        queue.flush()?;
        assert_eq!(queue.record("note", "n")?.as_deref(), Some(big.as_str()));
        assert_eq!(queue.records("note")?, vec![big]);
        assert_eq!(queue.record("agent", "n")?.as_deref(), Some("other kind"));
        queue.delete_record("note", "n")?;
        assert_eq!(queue.record("note", "n")?, None);
        queue.flush()?;
        assert_eq!(queue.status().queued_events, 0);
        assert_eq!(remote.inner.list_sessions(&SessionFilter::default())?.len(), 0);
        drop(queue);
        crate::memory::test_home::remove_folder(dir)?;
        Ok(())
    }

    #[test]
    fn test_flush_reports_a_pending_session_without_an_id() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cluaiz-outbox-test-{}", uuid::Uuid::new_v4().simple()));
        let outbox = Outbox::new(Arc::new(Generic::new(RamBackend::default())), dir.clone());
        let pending = outbox.shared.session_dir("missing-id");
        std::fs::create_dir_all(&pending)?;
        std::fs::write(pending.join("pending.jsonl"), "")?;
        let online = outbox.flush();
        let result = outbox.flush_for_switch();
        drop(outbox);
        crate::memory::test_home::remove_folder(dir)?;
        online?;
        assert!(result.unwrap_err().to_string().contains("no readable session id"));
        Ok(())
    }

#[test]
fn switch_flushes_nested_runs_and_rejects_corrupt_events() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("cluaiz-nested-{}", uuid::Uuid::new_v4().simple()));
    let remote = Arc::new(Generic::new(RamBackend::default()));
    let queue = Outbox::new(remote.clone(), dir.clone());
    let id = "auto_test/runs/run_test/agents/helper";
    let path = queue.shared.session_dir(id);
    std::fs::create_dir_all(&path)?;
    std::fs::write(path.join("session"), id)?;
    let event = Event { v: EVENT_VERSION, id: uuid::Uuid::new_v4().simple().to_string(), session: id.into(),
        seq: 1, ts: now_rfc3339(), kind: "message".into(), data: message("nested").data };
    queue.shared.write_pending(id, &[event.clone()])?;
    queue.flush_for_switch()?;
    assert_eq!(remote.read(id)?.events, vec![event]);
    std::fs::write(path.join("pending.jsonl"), "broken\n")?;
    assert!(queue.flush_for_switch().is_err());
    assert_eq!(std::fs::read_to_string(path.join("pending.jsonl"))?, "broken\n");
    drop(queue);
    crate::memory::test_home::remove_folder(dir)?;
    Ok(())
}
