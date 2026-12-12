//! Request limits: "at most N requests per window" for any N and any window length, several at once.
//!
//! Fixed windows counted from the Unix epoch: a window of `w` seconds runs from `k*w` to `(k+1)*w`.
//! Chosen because the reset time is exact and the same for every caller (`X-RateLimit-Reset` is the
//! window's end), and the state is one counter per key and window. Not chosen: a token bucket (its
//! "reset" is only an estimate of the refill) and a sliding log (one timestamp per request, so 5000 per
//! day keeps 5000 entries per key). The cost of fixed windows: up to twice the limit can pass around a
//! window's edge. Counters live in memory and start again when the Engine restarts.

use cluaiz_core::RateWindow;
use std::collections::HashMap;
use std::sync::Mutex;

/// The state of one limit for one caller
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct WindowState {
    pub max_requests: u64,
    pub window_seconds: u64,
    pub remaining: u64,
    /// Unix seconds when the current window ends
    pub reset_at: u64,
}

/// A request over a limit: the limit that refused it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limited {
    pub window: WindowState,
    /// Seconds until the refusing window ends (`Retry-After`), at least 1
    pub retry_after: u64,
}

/// Counters keyed by caller and window length
#[derive(Default)]
pub struct Limiter {
    counts: Mutex<HashMap<(String, u64), (u64, u64)>>,
}

fn window_end(now: u64, seconds: u64) -> u64 {
    (now / seconds + 1) * seconds
}

impl Limiter {
    /// Counts one request of `caller` against every limit. A refused request counts nothing. On success
    /// returns the tightest limit after counting (for the `X-RateLimit-*` headers).
    pub fn take(&self, caller: &str, limits: &[RateWindow], now: u64) -> Result<Option<WindowState>, Limited> {
        let mut counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        if counts.len() > 50_000 {
            counts.retain(|(_, seconds), (end, _)| *end > now && *seconds > 0);
        }
        let mut states = Vec::with_capacity(limits.len());
        for limit in limits.iter().filter(|l| l.window_seconds > 0) {
            let end = window_end(now, limit.window_seconds);
            let used = match counts.get(&(caller.to_string(), limit.window_seconds)) {
                Some((saved_end, used)) if *saved_end == end => *used,
                _ => 0,
            };
            let state = WindowState { max_requests: limit.max_requests, window_seconds: limit.window_seconds, remaining: limit.max_requests.saturating_sub(used), reset_at: end };
            if used >= limit.max_requests {
                return Err(Limited { window: WindowState { remaining: 0, ..state }, retry_after: (end - now).max(1) });
            }
            states.push(state);
        }
        for state in &mut states {
            let entry = counts.entry((caller.to_string(), state.window_seconds)).or_insert((state.reset_at, 0));
            if entry.0 != state.reset_at {
                *entry = (state.reset_at, 0);
            }
            entry.1 += 1;
            state.remaining -= 1;
        }
        Ok(states.into_iter().min_by_key(|s| s.remaining))
    }

    /// Whether `caller` is over a limit now, without counting (failed sign-ins are checked first)
    pub fn blocked(&self, caller: &str, limits: &[RateWindow], now: u64) -> Option<Limited> {
        self.peek(caller, limits, now).into_iter().find(|s| s.remaining == 0).map(|window| Limited { window, retry_after: (window.reset_at - now).max(1) })
    }

    /// Every limit of `caller` as it stands, without counting (`tokens.list`)
    pub fn peek(&self, caller: &str, limits: &[RateWindow], now: u64) -> Vec<WindowState> {
        let counts = self.counts.lock().unwrap_or_else(|e| e.into_inner());
        limits
            .iter()
            .filter(|l| l.window_seconds > 0)
            .map(|limit| {
                let end = window_end(now, limit.window_seconds);
                let used = match counts.get(&(caller.to_string(), limit.window_seconds)) {
                    Some((saved_end, used)) if *saved_end == end => *used,
                    _ => 0,
                };
                WindowState { max_requests: limit.max_requests, window_seconds: limit.window_seconds, remaining: limit.max_requests.saturating_sub(used), reset_at: end }
            })
            .collect()
    }
}

/// Seconds since the Unix epoch
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(max_requests: u64, window_seconds: u64) -> RateWindow {
        RateWindow { max_requests, window_seconds }
    }

    #[test]
    fn a_fixed_window_refuses_past_the_limit_and_names_the_exact_reset() {
        let limiter = Limiter::default();
        let limits = [w(3, 60)];
        // 1000 is 40 s into the window 960..1020
        for remaining in [2, 1, 0] {
            assert_eq!(limiter.take("k", &limits, 1000).unwrap().unwrap().remaining, remaining);
        }
        let refused = limiter.take("k", &limits, 1010).unwrap_err();
        assert_eq!((refused.window.reset_at, refused.retry_after, refused.window.remaining), (1020, 10, 0));
        assert!(limiter.blocked("k", &limits, 1019).is_some());
        // The next window starts empty; another caller has its own counter
        assert_eq!(limiter.take("k", &limits, 1020).unwrap().unwrap().remaining, 2);
        assert_eq!(limiter.take("other", &limits, 1010).unwrap().unwrap().remaining, 2);
    }

    #[test]
    fn several_limits_apply_at_once_and_a_refusal_counts_nothing() {
        let limiter = Limiter::default();
        let limits = [w(2, 60), w(3, 86_400)];
        assert!(limiter.take("k", &limits, 0).is_ok());
        assert!(limiter.take("k", &limits, 1).is_ok());
        assert_eq!(limiter.take("k", &limits, 2).unwrap_err().window.window_seconds, 60);
        assert!(limiter.take("k", &limits, 60).is_ok(), "new minute");
        let refused = limiter.take("k", &limits, 61).unwrap_err();
        assert_eq!((refused.window.window_seconds, refused.window.reset_at), (86_400, 86_400), "the day limit is spent");
        let day = limiter.peek("k", &limits, 61).into_iter().find(|s| s.window_seconds == 86_400).unwrap();
        assert_eq!(day.remaining, 0);
        // Any window length works: 100 per 7 days
        assert_eq!(limiter.take("w", &[w(100, 604_800)], 5).unwrap().unwrap().reset_at, 604_800);
    }

    #[test]
    fn no_limits_never_refuse() {
        let limiter = Limiter::default();
        for _ in 0..100 {
            assert_eq!(limiter.take("k", &[], 0), Ok(None));
        }
    }
}
