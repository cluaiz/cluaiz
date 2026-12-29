//! Background single-flight cache for `storage.usage`.
use super::usage::{scan_home, UsageKind, UsageSnapshot};
use cluaiz_core::EnvironmentManager;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

#[derive(Default)]
struct CacheState { home: PathBuf, cached: Option<UsageSnapshot>, in_flight: bool, generation: u64, stale: bool }

static CACHE: LazyLock<Mutex<CacheState>> = LazyLock::new(|| Mutex::new(CacheState::default()));

fn lock_cache(cache: &Mutex<CacheState>) -> MutexGuard<'_, CacheState> {
    cache.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn invalidate() { invalidate_in(&CACHE); }

fn invalidate_in(cache: &Mutex<CacheState>) {
    let mut state = lock_cache(cache);
    state.stale = true;
    state.generation = state.generation.wrapping_add(1);
}

fn format_snapshot(snap: Option<&UsageSnapshot>, counting: bool, kind: Option<UsageKind>) -> Value {
    let mut out = match snap {
        Some(s) => json!({ "disk": s.disk, "used_bytes": s.used_bytes, "counted_at": s.counted_at, "counting": counting, "kinds": s.kinds }),
        None => json!({ "disk": Value::Null, "used_bytes": 0, "counted_at": Value::Null, "counting": true, "kinds": [] }),
    };
    if let (Some(k), Some(obj)) = (kind, out.as_object_mut()) {
        let items = snap.and_then(|s| s.largest.get(&k).cloned()).unwrap_or_default();
        obj.insert("largest".into(), serde_json::to_value(items).unwrap_or_else(|_| json!([])));
    }
    out
}

fn start_if_needed(
    cache: &'static Mutex<CacheState>,
    home: &Path,
    kind: Option<UsageKind>,
    spawn: impl FnOnce(Box<dyn FnOnce() -> UsageSnapshot + Send>),
    scanner: impl FnOnce() -> UsageSnapshot + Send + 'static,
) -> Value {
    let (reply, ticket) = {
        let mut state = lock_cache(cache);
        if state.home != home {
            state.home = home.to_path_buf();
            state.cached = None;
            state.in_flight = false;
            state.stale = false;
            state.generation = state.generation.wrapping_add(1);
        }
        let need_scan = !state.in_flight && (state.cached.is_none() || state.stale);
        let ticket = if need_scan { state.in_flight = true; Some((state.home.clone(), state.generation)) } else { None };
        let counting = state.in_flight || state.cached.is_none();
        (format_snapshot(state.cached.as_ref(), counting, kind), ticket)
    };
    if let Some((start_home, start_gen)) = ticket {
        spawn(Box::new(move || {
            let snap = scanner();
            let mut state = lock_cache(cache);
            if state.home == start_home {
                state.in_flight = false;
                state.cached = Some(snap.clone());
                state.stale = state.generation != start_gen;
            }
            snap
        }));
    }
    reply
}

pub(crate) fn get_usage(env: EnvironmentManager, backup_dir: PathBuf, kind: Option<UsageKind>) -> Value {
    let home = env.local_dir.clone();
    start_if_needed(&CACHE, &home, kind, |job| { let _ = tokio::task::spawn_blocking(job); }, move || scan_home(&env, &backup_dir))
}

#[cfg(test)]
#[path = "storage_cache_test.rs"]
mod tests;
