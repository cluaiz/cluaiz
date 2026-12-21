//! Process-wide origin capacity, shared by plugin calls and automation workers.
use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_ACTIVE_PER_ORIGIN: usize = 4;
const MAX_ACTIVE_ORIGINS: usize = 256;

struct Slots {
    active: Mutex<HashMap<String, usize>>,
    changed: Condvar,
}

fn slots() -> &'static Slots {
    static SLOTS: OnceLock<Slots> = OnceLock::new();
    SLOTS.get_or_init(|| Slots { active: Mutex::new(HashMap::new()), changed: Condvar::new() })
}

pub(super) struct Permit(String);

impl Drop for Permit {
    fn drop(&mut self) {
        let slots = slots();
        let mut active = slots.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = active.get_mut(&self.0) {
            *count = count.saturating_sub(1);
            if *count == 0 { active.remove(&self.0); }
        }
        slots.changed.notify_all();
    }
}

pub(super) fn acquire(origin: &str, timeout: Duration) -> Result<Permit, &'static str> {
    let slots = slots();
    let started = Instant::now();
    let mut active = slots.active.lock().map_err(|_| "Origin capacity unavailable")?;
    loop {
        let count = active.get(origin).copied().unwrap_or(0);
        if count < MAX_ACTIVE_PER_ORIGIN && (count > 0 || active.len() < MAX_ACTIVE_ORIGINS) {
            *active.entry(origin.to_owned()).or_default() += 1;
            return Ok(Permit(origin.to_owned()));
        }
        let left = timeout.saturating_sub(started.elapsed());
        if left.is_zero() { return Err("Origin capacity deadline exceeded"); }
        let (next, _) = slots.changed.wait_timeout(active, left).map_err(|_| "Origin capacity unavailable")?;
        active = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workers_share_capacity_and_other_origins_remain_independent() {
        let origin = "https://capacity.test";
        let permits: Vec<_> = (0..MAX_ACTIVE_PER_ORIGIN).map(|_| acquire(origin, Duration::ZERO).unwrap()).collect();
        assert!(std::thread::spawn(move || acquire(origin, Duration::ZERO).is_err()).join().unwrap());
        assert!(acquire("https://capacity.test:8443", Duration::ZERO).is_ok());
        drop(permits);
        assert!(acquire(origin, Duration::ZERO).is_ok());
    }
}
