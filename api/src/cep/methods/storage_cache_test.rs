use super::*;
use super::super::usage::{KindUsage, LargestItem};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn sample_snap(used: u64) -> UsageSnapshot {
    let mut largest = HashMap::new();
    largest.insert(
        UsageKind::Models,
        vec![LargestItem { id: "m1".into(), name: "Model 1".into(), bytes: used }],
    );
    UsageSnapshot {
        disk: None,
        used_bytes: used,
        counted_at: "2026-12-29T10:00:00Z".into(),
        kinds: vec![KindUsage { kind: UsageKind::Models, bytes: used, count: Some(1) }],
        largest,
    }
}

#[test]
fn cache_is_single_flight_non_blocking_and_invalidates() {
    static TEST_CACHE: LazyLock<Mutex<CacheState>> = LazyLock::new(|| Mutex::new(CacheState::default()));
    let home = PathBuf::from("/fake/home");
    let spawns = Arc::new(AtomicUsize::new(0));
    let pending: Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>> =
        Arc::new(Mutex::new(Vec::new()));

    let queue_job = |pending: &Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>,
                     spawns: &Arc<AtomicUsize>| {
        let pending = Arc::clone(pending);
        let spawns = Arc::clone(spawns);
        move |job| {
            spawns.fetch_add(1, Ordering::SeqCst);
            pending.lock().unwrap().push(job);
        }
    };

    // First call starts one scan and returns immediately without waiting.
    let first = start_if_needed(&TEST_CACHE, &home, None, queue_job(&pending, &spawns), || sample_snap(100));
    assert_eq!(first["counting"], true);
    assert!(first["counted_at"].is_null());
    assert_eq!(first["used_bytes"], 0);
    assert!(first.get("largest").is_none());
    assert_eq!(spawns.load(Ordering::SeqCst), 1);

    // Second call while in flight must NOT start another scan.
    let second = start_if_needed(&TEST_CACHE, &home, None, queue_job(&pending, &spawns), || sample_snap(200));
    assert_eq!(second["counting"], true);
    assert_eq!(spawns.load(Ordering::SeqCst), 1);

    // Finish first scan.
    let job = pending.lock().unwrap().remove(0);
    job();

    // Without kind: no largest field.
    let ready = start_if_needed(&TEST_CACHE, &home, None, queue_job(&pending, &spawns), || sample_snap(999));
    assert_eq!(ready["counting"], false);
    assert_eq!(ready["used_bytes"], 100);
    assert!(ready.get("largest").is_none());
    assert_eq!(spawns.load(Ordering::SeqCst), 1);

    // With kind: largest field included.
    let with_kind =
        start_if_needed(&TEST_CACHE, &home, Some(UsageKind::Models), queue_job(&pending, &spawns), || sample_snap(999));
    assert_eq!(with_kind["largest"][0]["id"], "m1");
    assert_eq!(spawns.load(Ordering::SeqCst), 1);

    // Invalidate triggers a new background scan while still answering with the previous snapshot.
    invalidate_in(&TEST_CACHE);
    let stale_reply =
        start_if_needed(&TEST_CACHE, &home, None, queue_job(&pending, &spawns), || sample_snap(555));
    assert_eq!(stale_reply["counting"], true);
    assert_eq!(stale_reply["used_bytes"], 100);
    assert_eq!(spawns.load(Ordering::SeqCst), 2);

    let job = pending.lock().unwrap().remove(0);
    job();
    let refreshed = start_if_needed(&TEST_CACHE, &home, None, queue_job(&pending, &spawns), || sample_snap(777));
    assert_eq!(refreshed["counting"], false);
    assert_eq!(refreshed["used_bytes"], 555);
}

#[test]
fn invalidate_during_inflight_scan_marks_cache_stale() {
    static TEST_CACHE_2: LazyLock<Mutex<CacheState>> = LazyLock::new(|| Mutex::new(CacheState::default()));
    let home = PathBuf::from("/fake/home2");
    let job_slot: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>> = Arc::new(Mutex::new(None));
    let slot_clone = Arc::clone(&job_slot);
    let _ = start_if_needed(
        &TEST_CACHE_2,
        &home,
        None,
        move |job| *slot_clone.lock().unwrap() = Some(job),
        || sample_snap(10),
    );
    invalidate_in(&TEST_CACHE_2);
    let job = job_slot.lock().unwrap().take().unwrap();
    job();
    assert!(TEST_CACHE_2.lock().unwrap().stale);
}

#[test]
fn an_old_count_and_a_failed_count_are_made_again() {
    static CACHE_3: LazyLock<Mutex<CacheState>> = LazyLock::new(|| Mutex::new(CacheState::default()));
    let home = PathBuf::from("/fake/home3");
    let ask = |scan: fn() -> UsageSnapshot| start_if_needed(&CACHE_3, &home, None, |job| job(), scan);
    ask(|| panic!("a folder that cannot be read"));
    assert!(!CACHE_3.lock().unwrap().in_flight);
    ask(|| sample_snap(10));
    assert_eq!(ask(|| sample_snap(20))["used_bytes"], 10);
    assert!(!CACHE_3.lock().unwrap().in_flight);
    let Some(past) = Instant::now().checked_sub(OLD * 2) else { return };
    CACHE_3.lock().unwrap().counted = Some(past);
    ask(|| sample_snap(20));
    assert_eq!(ask(|| sample_snap(30))["used_bytes"], 20);
}
