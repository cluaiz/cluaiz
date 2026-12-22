//! When a request to a provider is sent again: a rate limit (after the wait the provider names),
//! a busy provider, a connection that did not open, or an answer that came back empty. Every
//! wait ends early when the person cancels.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::errors::Failure;

/// Tries after the first, for a rate limit or a busy provider
const MOST_TRIES: u32 = 2;
/// The longest wait a provider may name for a rate limit; a longer one (a limit per hour or per
/// day) returns the error at once
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// An answer with no text, thinking or call is asked for once more
pub(super) const EMPTY_ANSWER_TRIES: u32 = 1;

/// How long to wait before try `attempt` (1 for the first retry) after `failure`; None: no retry.
/// A rate limit waits the time the provider names (Gemini "retry in 37.4s", Anthropic
/// `retry-after: 30`, OpenAI "try again in 1m0s"); one longer than LONGEST_WAIT goes back at once,
/// since a shorter wait would only be refused again.
pub(super) fn wait_after(
    failure: Failure,
    attempt: u32,
    retry_after: Option<Duration>,
) -> Option<Duration> {
    if attempt > MOST_TRIES {
        return None;
    }
    match failure {
        Failure::RateLimited => match retry_after {
            Some(wait) if wait > LONGEST_WAIT => None,
            Some(wait) => Some(wait),
            None => Some(Duration::from_secs(2u64 << attempt.min(3))),
        },
        Failure::Busy => Some(Duration::from_secs(if attempt == 1 { 1 } else { 3 })),
        _ => None,
    }
}

/// A connection that did not open or timed out is tried once more
pub(super) fn wait_after_send_error(error: &reqwest::Error, attempt: u32) -> Option<Duration> {
    (attempt == 1 && (error.is_connect() || error.is_timeout())).then(|| Duration::from_secs(1))
}

/// The provider's `Retry-After` header in seconds
pub(super) fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let seconds: f64 = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

/// The wait a provider names in its message ("Please try again in 8.27s", "in 450ms", "in 1m0s",
/// Gemini's "Please retry in 37.4s"), else Gemini's `"retryDelay": "37s"`, when it sends no
/// `Retry-After` header
pub(super) fn retry_after_text(body: &str) -> Option<Duration> {
    let lower = body.to_lowercase();
    let named = ["try again in ", "retry in "]
        .iter()
        .filter_map(|phrase| lower.find(phrase).map(|at| &lower[at + phrase.len()..]))
        .find_map(duration);
    named.or_else(|| {
        let after = &lower[lower.find("\"retrydelay\"")? + "\"retrydelay\"".len()..];
        duration(after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?)
    })
}

/// A duration at the start of `text`: "8.27s", "450ms", "1m", "1m0s", "2m30s", "1h2m"; a bare
/// number is seconds
fn duration(text: &str) -> Option<Duration> {
    let mut rest = text;
    let mut seconds = 0.0;
    let mut found = false;
    loop {
        let number: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let Ok(value) = number.parse::<f64>() else { break };
        rest = &rest[number.len()..];
        let unit: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        rest = &rest[unit.len()..];
        seconds += value * match unit.as_str() {
            u if u.starts_with("ms") || u.starts_with("milli") => 0.001,
            u if u.starts_with('h') => 3600.0,
            u if u.starts_with('m') => 60.0,
            _ => 1.0,
        };
        found = true;
        // "1m0s": the next part follows at once; anything else ends the duration
        if !rest.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
    }
    (found && seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

/// Waits `wait`; false when the person cancelled meanwhile
pub(super) async fn pause(wait: Duration, cancel: Option<&AtomicBool>) -> bool {
    let end = tokio::time::Instant::now() + wait;
    while tokio::time::Instant::now() < end {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100).min(end - tokio::time::Instant::now())).await;
    }
    !cancel.is_some_and(|c| c.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_follow_the_kind_and_the_providers_word() {
        assert_eq!(
            retry_after_text("Please try again in 8.27s. Need more tokens?"),
            Some(Duration::from_secs_f64(8.27))
        );
        assert_eq!(
            retry_after_text("try again in 450ms"),
            Some(Duration::from_millis(450))
        );
        assert_eq!(
            retry_after_text("Try again in 1m."),
            Some(Duration::from_secs(60))
        );
        assert_eq!(retry_after_text("slow down"), None);
        assert_eq!(retry_after_text("Please try again in 1m0s."), Some(Duration::from_secs(60)));
        assert_eq!(retry_after_text("try again in 2m30s"), Some(Duration::from_secs(150)));
        assert_eq!(retry_after_text("try again in 1h2m"), Some(Duration::from_secs(3720)));
        // "retry in" with no number: Gemini's retryDelay names it
        assert_eq!(
            retry_after_text(r#"{"error":{"message":"Please retry in a moment.","details":[{"retryDelay": "17s"}]}}"#),
            Some(Duration::from_secs(17))
        );
        // Gemini names its wait in the message and in `details[].retryDelay`
        assert_eq!(
            retry_after_text("You exceeded your current quota. Please retry in 37.4s."),
            Some(Duration::from_secs_f64(37.4))
        );
        assert_eq!(
            retry_after_text(r#"{"error":{"code":429,"details":[{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay": "12s"}]}}"#),
            Some(Duration::from_secs(12))
        );
        // A rate limit waits what the provider says, at most LONGEST_WAIT; a busy provider 1s then 3s
        assert_eq!(
            wait_after(Failure::RateLimited, 1, Some(Duration::from_secs(8))),
            Some(Duration::from_secs(8))
        );
        // A named wait up to a minute is waited whole; a longer one goes back at once
        assert_eq!(
            wait_after(Failure::RateLimited, 1, Some(Duration::from_secs(60))),
            Some(Duration::from_secs(60))
        );
        assert_eq!(wait_after(Failure::RateLimited, 1, Some(Duration::from_secs(90))), None);
        let gemini = retry_after_text("Please retry in 37.4s.");
        assert_eq!(wait_after(Failure::RateLimited, 1, gemini), Some(Duration::from_secs_f64(37.4)));
        let hourly = retry_after_text("Rate limit reached for requests per day. Please try again in 1h2m.");
        assert_eq!(hourly, Some(Duration::from_secs(3720)));
        assert_eq!(wait_after(Failure::RateLimited, 1, hourly), None);
        let groq = retry_after_text("Please try again in 8.27s.");
        assert_eq!(wait_after(Failure::RateLimited, 1, groq), Some(Duration::from_secs_f64(8.27)));
        // Without a named wait: 4 s, then 8 s
        assert_eq!(wait_after(Failure::RateLimited, 1, None), Some(Duration::from_secs(4)));
        assert_eq!(wait_after(Failure::RateLimited, 2, None), Some(Duration::from_secs(8)));
        assert_eq!(
            wait_after(Failure::Busy, 2, None),
            Some(Duration::from_secs(3))
        );
        assert_eq!(wait_after(Failure::Busy, 3, None), None);
        // Never for a quota, a refused key, a full context or anything else
        for failure in [
            Failure::Quota,
            Failure::Key,
            Failure::ContextFull,
            Failure::NoModel,
            Failure::Other,
        ] {
            assert_eq!(wait_after(failure, 1, Some(Duration::from_secs(1))), None);
        }
    }
}
