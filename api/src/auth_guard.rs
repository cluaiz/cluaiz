//! The key checks of the auth middleware (`auth.rs`): expiry, where a key may be used from, request
//! limits, failed sign-ins per client address, the App's origin, the access log and security alerts.
//! Every check is a setting in `auth` (`config/settings.json`) or on the key; the defaults keep the
//! behaviour from before these checks existed (only expiry, which a key never has by default).

use axum::{
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use cluaiz_core::{AccessLogMode, AuthSettings, RateWindow};
use cluaiz_security::access_log::{AccessEntry, AccessLog};
use cluaiz_security::alerts::Alerts;
use cluaiz_security::api_keys::{ApiToken, KeySources};
use cluaiz_security::rate_limit::{unix_now, Limited, Limiter, WindowState};
use serde_json::json;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

/// Requests per key and window
pub static KEY_LIMITS: LazyLock<Limiter> = LazyLock::new(Limiter::default);
/// Wrong keys per client address (`auth.rate_limit.failed_auth_per_minute`)
static FAILED: LazyLock<Limiter> = LazyLock::new(Limiter::default);
/// Wrong keys per client address for the `bad_key_burst` alert (counted even while limits are off)
static FAILED_FOR_ALERT: LazyLock<Limiter> = LazyLock::new(Limiter::default);
pub static ACCESS: LazyLock<AccessLog> = LazyLock::new(|| if cfg!(test) { AccessLog::new(test_dir().join("access.jsonl"), 1 << 20) } else { AccessLog::in_home() });
pub static ALERTS: LazyLock<Alerts> = LazyLock::new(|| if cfg!(test) { Alerts::new(test_dir().join("security-alerts.json")) } else { Alerts::in_home() });

/// Unit tests write their log and alerts here, never into a Cluaiz home
fn test_dir() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("cluaiz-auth-guard-{}", std::process::id()))
}
/// (key, address) pairs that signed in before; loaded once from the access log
static SEEN: LazyLock<Mutex<HashSet<(String, String)>>> = LazyLock::new(|| Mutex::new(ACCESS.seen_ips()));

/// Origins of the App's window (Tauri 2: `tauri://localhost` on macOS and Linux,
/// `http(s)://tauri.localhost` on Windows and Android)
pub const APP_ORIGINS: [&str; 3] = ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"];

/// Who sent a request, for the access log
pub struct Client {
    pub ip: String,
    /// A loopback address, or no address at all (the local native pipe)
    pub loopback: bool,
    pub user_agent: String,
    pub route: String,
}

impl Client {
    pub fn log(&self, settings: &AuthSettings, key: &str, result: &str) {
        let wanted = match settings.access_log {
            AccessLogMode::Off => false,
            AccessLogMode::All => true,
            AccessLogMode::Denials => result != "ok",
        };
        if wanted {
            ACCESS.record(&AccessEntry {
                ts: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                key: key.to_string(),
                ip: self.ip.clone(),
                user_agent: self.user_agent.clone(),
                route: self.route.clone(),
                result: result.to_string(),
            });
        }
    }
}

/// Whether the request comes from the App's window
pub fn is_app_origin(headers: &HeaderMap) -> bool {
    headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok()).is_some_and(|o| APP_ORIGINS.contains(&o.trim_end_matches('/')))
}

/// A refusal with a machine-readable `code`
pub fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({ "error": status.canonical_reason().unwrap_or("Error"), "code": code, "message": message }))).into_response()
}

/// `X-RateLimit-*` of one window
pub fn limit_headers(headers: &mut HeaderMap, state: &WindowState) {
    for (name, value) in [("x-ratelimit-limit", state.max_requests), ("x-ratelimit-remaining", state.remaining), ("x-ratelimit-reset", state.reset_at)] {
        if let Ok(value) = HeaderValue::from_str(&value.to_string()) {
            headers.insert(name, value);
        }
    }
}

/// HTTP 429 with `Retry-After` and the refusing window's `X-RateLimit-*`
pub fn too_many(code: &str, limited: &Limited) -> Response {
    let message = format!(
        "At most {} requests per {} seconds; the window resets at {} (Unix time)",
        limited.window.max_requests, limited.window.window_seconds, limited.window.reset_at
    );
    let mut response = refuse(StatusCode::TOO_MANY_REQUESTS, code, &message);
    if let Ok(value) = HeaderValue::from_str(&limited.retry_after.to_string()) {
        response.headers_mut().insert(axum::http::header::RETRY_AFTER, value);
    }
    limit_headers(response.headers_mut(), &limited.window);
    response
}

/// The limits of a key: its own, else the global ones while `auth.rate_limit.enabled` is on
pub fn key_limits(settings: &AuthSettings, key: &ApiToken) -> Vec<RateWindow> {
    match &key.rate_limits {
        Some(own) => own.clone(),
        None if settings.rate_limit.enabled => settings.rate_limit.limits.clone(),
        None => Vec::new(),
    }
}

fn failed_window(settings: &AuthSettings) -> [RateWindow; 1] {
    [RateWindow { max_requests: settings.rate_limit.failed_auth_per_minute, window_seconds: 60 }]
}

/// HTTP 429 when this address sent too many wrong keys this minute (only while limits are on)
pub fn failed_blocked(settings: &AuthSettings, client: &Client) -> Option<Response> {
    if !settings.rate_limit.enabled {
        return None;
    }
    let limited = FAILED.blocked(&client.ip, &failed_window(settings), unix_now())?;
    client.log(settings, "unknown", "rate_limited");
    // A blocked attempt is still a wrong key: count it for the alert, or a failed-auth limit below
    // the alert level would hide every burst (run 114)
    count_for_alert(settings, client, unix_now());
    Some(too_many("too_many_failed_auth", &limited))
}

/// Counts a wrong key from this address, logs it and raises `bad_key_burst` past the alert threshold
pub fn wrong_key(settings: &AuthSettings, client: &Client) {
    client.log(settings, "unknown", "bad_key");
    let now = unix_now();
    if settings.rate_limit.enabled {
        let _ = FAILED.take(&client.ip, &failed_window(settings), now);
    }
    count_for_alert(settings, client, now);
}

/// Counts one wrong key toward `bad_key_burst` and raises it past `auth.alert_bad_keys_per_minute`
fn count_for_alert(settings: &AuthSettings, client: &Client, now: u64) {
    let alert = [RateWindow { max_requests: settings.alert_bad_keys_per_minute, window_seconds: 60 }];
    if FAILED_FOR_ALERT.take(&client.ip, &alert, now).is_err() {
        let message = format!("More than {} wrong API keys in one minute from {}", settings.alert_bad_keys_per_minute, client.ip);
        ALERTS.raise("bad_key_burst", None, Some(&client.ip), message, chrono::Utc::now());
    }
}

/// Checks a valid key: expiry, source and limits. `Ok` carries the tightest window for the headers.
pub fn check_key(settings: &AuthSettings, client: &Client, key: &ApiToken) -> Result<Option<WindowState>, Response> {
    let now = chrono::Utc::now();
    if key.is_expired(now) {
        client.log(settings, &key.name, "expired");
        return Err(refuse(StatusCode::UNAUTHORIZED, "token_expired", "This API key has expired. Ask the owner to rotate it (tokens.rotate)."));
    }
    if key.sources == KeySources::Loopback && !client.loopback {
        client.log(settings, &key.name, "source_denied");
        return Err(refuse(StatusCode::FORBIDDEN, "source_not_allowed", "This API key may be used only from the Engine's own machine"));
    }
    let window = match KEY_LIMITS.take(&format!("key:{}", key.name), &key_limits(settings, key), unix_now()) {
        Ok(window) => window,
        Err(limited) => {
            client.log(settings, &key.name, "rate_limited");
            let message = format!("API key '{}' hit its limit of {} requests per {} seconds", key.name, limited.window.max_requests, limited.window.window_seconds);
            ALERTS.raise("rate_limited", Some(&key.name), None, message, now);
            return Err(too_many("rate_limited", &limited));
        }
    };
    if !cfg!(test) {
        cluaiz_security::key_usage::touch(&key.name);
    }
    client.log(settings, &key.name, "ok");
    let first_time = SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert((key.name.clone(), client.ip.clone()));
    if first_time {
        ALERTS.raise("new_ip", Some(&key.name), Some(&client.ip), format!("API key '{}' was used from a new address {}", key.name, client.ip), now);
    }
    if let Some(at) = key.expires_at.as_deref().and_then(cluaiz_security::parse_expiry) {
        if (at - now).num_days() < i64::from(settings.alert_expiry_days) {
            ALERTS.raise("expires_soon", Some(&key.name), None, format!("API key '{}' expires at {}", key.name, at.to_rfc3339()), now);
        }
    }
    Ok(window)
}

/// Each limit of a key as it stands now (`tokens.list`)
pub fn key_windows(settings: &AuthSettings, key: &ApiToken) -> Vec<WindowState> {
    KEY_LIMITS.peek(&format!("key:{}", key.name), &key_limits(settings, key), unix_now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_core::KeyStorage;

    fn client(ip: &str, loopback: bool) -> Client {
        Client { ip: ip.into(), loopback, user_agent: String::new(), route: "/v1/models".into() }
    }

    fn quiet() -> AuthSettings {
        AuthSettings { access_log: AccessLogMode::Off, ..AuthSettings::default() }
    }

    #[test]
    fn a_loopback_key_is_refused_from_the_network_and_an_expired_key_gets_token_expired() {
        let settings = quiet();
        let mut key = ApiToken::new("guard-src", "sk-cluaiz-test0000aaaa1111", KeyStorage::Hash, chrono::Utc::now());
        key.sources = KeySources::Loopback;
        let refused = check_key(&settings, &client("192.168.1.9", false), &key).unwrap_err();
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        key.expires_at = Some("2000-01-01T00:00:00Z".into());
        assert_eq!(check_key(&settings, &client("127.0.0.1", true), &key).unwrap_err().status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn a_key_with_its_own_limit_gets_429_with_retry_after_and_rate_headers() {
        let settings = quiet();
        let mut key = ApiToken::new("guard-limit", "sk-cluaiz-test0000bbbb2222", KeyStorage::Hash, chrono::Utc::now());
        assert!(key_limits(&settings, &key).is_empty(), "limits are off by default");
        key.rate_limits = Some(vec![RateWindow { max_requests: 2, window_seconds: 3600 }]);
        let local = client("127.0.0.1", true);
        assert_eq!(check_key(&settings, &local, &key).unwrap().unwrap().remaining, 1);
        assert!(check_key(&settings, &local, &key).is_ok());
        let refused = check_key(&settings, &local, &key).unwrap_err();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        let h = refused.headers();
        assert!(h.get("retry-after").is_some());
        assert_eq!(h.get("x-ratelimit-limit").unwrap(), "2");
        assert_eq!(h.get("x-ratelimit-remaining").unwrap(), "0");
        assert_eq!(key_windows(&settings, &key)[0].remaining, 0);
    }

    #[test]
    fn a_burst_raises_its_alert_even_when_the_failed_auth_limit_is_below_the_alert_level() {
        let mut settings = quiet();
        settings.rate_limit.enabled = true;
        settings.rate_limit.failed_auth_per_minute = 3;
        settings.alert_bad_keys_per_minute = 5;
        let ip = "10.11.12.13";
        let from = client(ip, false);
        for _ in 0..12 {
            if failed_blocked(&settings, &from).is_none() {
                wrong_key(&settings, &from);
            }
        }
        let burst = ALERTS.list(false, 1000).into_iter().any(|a| a.kind == "bad_key_burst" && a.ip.as_deref() == Some(ip));
        assert!(burst, "run 114: blocked attempts must still count toward bad_key_burst");
    }

    #[test]
    fn the_app_origin_is_recognised() {
        let mut headers = HeaderMap::new();
        assert!(!is_app_origin(&headers));
        headers.insert(axum::http::header::ORIGIN, HeaderValue::from_static("http://tauri.localhost"));
        assert!(is_app_origin(&headers));
        headers.insert(axum::http::header::ORIGIN, HeaderValue::from_static("http://localhost:1420"));
        assert!(!is_app_origin(&headers));
    }
}
