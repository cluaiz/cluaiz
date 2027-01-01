//! Serving settings (`serving` in `config/settings.json`): how chat requests for the loaded model wait
//! their turn (read by the chat admission queue, `api/src/handlers/chat/admission.rs`); and the limits
//! of API access (`auth`, read by `tokens.*`); and operations (`ops`: the `/metrics` route). Authentication on/off, tokens, host and port stay in
//! `permission.json`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServingSettings {
    /// Chat turns that may wait at once; one more gets HTTP 429 `busy` with Retry-After
    pub max_queued: usize,
    /// Turns of one organisation that may wait at once (0: only `max_queued` applies)
    pub per_org_max_queued: usize,
    /// Seconds a turn may wait for the model before it gets HTTP 429 `busy`
    pub queue_timeout_seconds: u64,
    /// Sequences the loaded model's context holds at once (llama-server `--parallel`): llama.cpp's
    /// `n_seq_max`. 1 keeps one KV sequence, the Engine's behaviour before slots existed. Read when a
    /// model loads.
    pub slots: u32,
    /// Context tokens of each slot; 0: the model's planned context is shared by the slots (llama-server
    /// divides `--ctx-size` by `--parallel` the same way). Read when a model loads.
    pub ctx_per_slot: u32,
    /// Run the chat model in its own process (`cluaiz_runtime::runner`), so that a crash of llama.cpp or
    /// the graphics driver ends the requests on that model and not the server. Read when a model loads.
    pub isolate_models: bool,
    /// Crashes of one model in a row after which it is not started again for `crash_pause_seconds`
    /// (0: no limit)
    pub crash_limit: u32,
    pub crash_pause_seconds: u64,
    /// Bytes of an answer that may wait for a client that reads slower than the model writes; beyond that
    /// its request ends with an error (0: no limit)
    pub max_unread_bytes: usize,
}

/// Most slots one context may hold (llama.cpp's `LLAMA_MAX_SEQ`)
pub const MAX_SLOTS: u32 = 256;

impl Default for ServingSettings {
    fn default() -> Self {
        Self { max_queued: 64, per_org_max_queued: 16, queue_timeout_seconds: 60, slots: 1, ctx_per_slot: 0, isolate_models: false, crash_limit: 3, crash_pause_seconds: 60, max_unread_bytes: 1024 * 1024 }
    }
}

impl ServingSettings {
    /// A partial update (only the keys a client changed); unknown keys and bad values are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let patch = patch.as_object().ok_or("serving settings update must be a JSON object")?;
        let settings: Self = merge_flat(self, patch)?;
        if settings.queue_timeout_seconds == 0 {
            return Err("queue_timeout_seconds must be at least 1".into());
        }
        if settings.slots == 0 || settings.slots > MAX_SLOTS {
            return Err(format!("slots must be 1 to {MAX_SLOTS}"));
        }
        Ok(settings)
    }

    /// The context the model loads with: `ctx_per_slot` for each slot, or the planned context `planned`
    /// when no per-slot size is set (the slots share it)
    pub fn context_tokens(&self, planned: u32) -> u32 {
        match self.ctx_per_slot {
            0 => planned,
            per_slot => per_slot.saturating_mul(self.slots.max(1)),
        }
    }
}

/// API access (`auth` in `config/settings.json`): limits and sign-in by OpenID Connect
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthSettings {
    /// API keys the owner may make (`tokens.create`)
    pub max_api_keys: usize,
    pub oidc: OidcSettings,
    /// How `permission.json` keeps API keys: `plain` (the key itself, so `tokens.show` can show it again)
    /// or `hash` (only its SHA-256 and a hint; the key is shown once, when it is made)
    pub key_storage: KeyStorage,
    /// Requests whose `Origin` is the App's (Tauri) origin are served; off: refused with HTTP 403
    pub app_access: bool,
    pub rate_limit: RateLimitSettings,
    /// What goes into the access log (`access.jsonl`): `denials` (refused sign-ins and calls), `all`
    /// (every request with a key or a wrong key) or `off`
    pub access_log: AccessLogMode,
    /// Wrong keys from one client address in one minute that raise a `bad_key_burst` alert
    pub alert_bad_keys_per_minute: u64,
    /// A key that expires within this many days raises an `expires_soon` alert when it is used
    pub alert_expiry_days: u32,
    /// Days an invitation to an organisation is good for when `invites.create` names no other number
    pub invite_days: u32,
    /// Largest picture of a user (`users.update`), in KB; at most [`MAX_PICTURE_KB`]
    pub max_picture_kb: u32,
}

/// `auth.max_picture_kb` goes no higher: every colleague loads the picture
pub const MAX_PICTURE_KB: u32 = 2048;

/// `auth.access_log`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessLogMode {
    #[default]
    Denials,
    All,
    Off,
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self { max_api_keys: 5, oidc: OidcSettings::default(), key_storage: KeyStorage::Plain, app_access: true, rate_limit: RateLimitSettings::default(), access_log: AccessLogMode::Denials, alert_bad_keys_per_minute: 10, alert_expiry_days: 7, invite_days: 7, max_picture_kb: 200 }
    }
}

/// How API keys are kept in `permission.json`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyStorage {
    #[default]
    Plain,
    Hash,
}

/// One request limit: at most `max_requests` in each window of `window_seconds` (60 per minute, 1000 per
/// hour, 100 per 7 days...)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateWindow {
    pub max_requests: u64,
    pub window_seconds: u64,
}

/// Request limits for API keys (`auth.rate_limit`); off by default. Fixed windows counted from the Unix
/// epoch, so the reset time of every window is exact (see `security/src/rate_limit.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RateLimitSettings {
    /// Apply `limits` to keys without their own, and `failed_auth_per_minute` to client addresses
    pub enabled: bool,
    /// Every limit applies at once (for example per minute and per day)
    pub limits: Vec<RateWindow>,
    /// Requests with a wrong key that one client address may send per minute; more get HTTP 429
    pub failed_auth_per_minute: u64,
}

impl Default for RateLimitSettings {
    fn default() -> Self {
        Self { enabled: false, limits: vec![RateWindow { max_requests: 60, window_seconds: 60 }], failed_auth_per_minute: 20 }
    }
}

/// Checks a list of limits (the global one or a key's own)
pub fn check_windows(limits: &[RateWindow]) -> Result<(), String> {
    if limits.iter().any(|w| w.max_requests == 0 || w.window_seconds == 0) {
        return Err("each limit needs max_requests and window_seconds of at least 1".into());
    }
    Ok(())
}

/// OpenID Connect: a bearer JWT of this issuer is a user `u_oidc_<hash of sub>`; off while `issuer` is empty
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OidcSettings {
    /// The issuer URL (its `/.well-known/openid-configuration` names the keys)
    pub issuer: String,
    /// The `aud` a token must name (the client id the App or proxy signs in with)
    pub audience: String,
    /// A claim whose value is reported as the user's role (empty: none)
    pub role_claim: String,
    /// Seconds the issuer's keys are kept before they are read again
    pub jwks_cache_seconds: u64,
}

impl Default for OidcSettings {
    fn default() -> Self {
        Self { issuer: String::new(), audience: String::new(), role_claim: String::new(), jwks_cache_seconds: 3600 }
    }
}

impl AuthSettings {
    /// A partial update; unknown keys and bad values are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let patch = patch.as_object().ok_or("auth settings update must be a JSON object")?;
        let settings: Self = merge_flat(self, patch)?;
        // https, or plain http on this machine only (a sign-in service running next to the Engine)
        let issuer = settings.oidc.issuer.as_str();
        let local = ["http://127.0.0.1", "http://localhost"].iter().any(|p| issuer.starts_with(p));
        if !issuer.is_empty() && (settings.oidc.audience.is_empty() || !(issuer.starts_with("https://") || local)) {
            return Err("auth.oidc needs an https:// issuer (http only on 127.0.0.1 or localhost) and an audience".into());
        }
        if settings.max_api_keys == 0 || settings.max_api_keys > 10_000 {
            return Err("max_api_keys must be 1 to 10000".into());
        }
        if !(1..=MAX_PICTURE_KB).contains(&settings.max_picture_kb) {
            return Err(format!("max_picture_kb must be 1 to {MAX_PICTURE_KB}"));
        }
        check_windows(&settings.rate_limit.limits).map_err(|e| format!("rate_limit: {e}"))?;
        if settings.rate_limit.failed_auth_per_minute == 0 {
            return Err("rate_limit.failed_auth_per_minute must be at least 1".into());
        }
        if settings.alert_bad_keys_per_minute == 0 {
            return Err("alert_bad_keys_per_minute must be at least 1".into());
        }
        Ok(settings)
    }
}

/// Operations settings (`ops` in `config/settings.json`)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OpsSettings {
    /// `GET /metrics` answers in the Prometheus text format (behind the same API auth as every route);
    /// off: 404
    pub metrics_enabled: bool,
    /// Longest range `usage.get` reads, in days
    pub usage_max_days: u32,
    /// Folder `system.backup` writes to; empty: `<CLUAIZ_HOME>/backups`
    pub backup_dir: String,
}

impl Default for OpsSettings {
    fn default() -> Self {
        Self { metrics_enabled: false, usage_max_days: 366, backup_dir: String::new() }
    }
}

impl OpsSettings {
    /// A partial update; unknown keys are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        merge_flat(self, patch.as_object().ok_or("ops settings update must be a JSON object")?)
    }
}

/// What the Engine keeps of the things the AI made (`artifacts` in `config/settings.json`)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArtifactSettings {
    /// Versions kept of one item, the newest included; 0: all
    pub keep_versions: u32,
    /// Largest file, in MB. A call cannot carry more than `media.limits.max_input_bytes` either
    pub max_file_mb: u32,
}

impl Default for ArtifactSettings {
    fn default() -> Self {
        Self { keep_versions: 20, max_file_mb: 25 }
    }
}

impl ArtifactSettings {
    /// A partial update; unknown keys and bad values are an error
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        let settings: Self = merge_flat(self, patch.as_object().ok_or("artifacts settings update must be a JSON object")?)?;
        if settings.max_file_mb == 0 {
            return Err("max_file_mb must be at least 1".into());
        }
        Ok(settings)
    }

    pub fn max_file_bytes(&self) -> u64 {
        u64::from(self.max_file_mb) * crate::MIB
    }
}

/// `base` with the top-level fields of `patch` replaced
pub(crate) fn merge_flat<T: Serialize + serde::de::DeserializeOwned>(base: &T, patch: &serde_json::Map<String, serde_json::Value>) -> Result<T, String> {
    let mut merged = serde_json::to_value(base).map_err(|e| e.to_string())?;
    if let Some(fields) = merged.as_object_mut() {
        for (key, value) in patch {
            fields.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(merged).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serving_and_auth_patches_are_checked() {
        let s = ServingSettings::default().merged_with(&serde_json::json!({ "max_queued": 2 })).unwrap();
        assert_eq!((s.max_queued, s.per_org_max_queued, s.queue_timeout_seconds), (2, 16, 60));
        assert!(ServingSettings::default().merged_with(&serde_json::json!({ "queue_timeout_seconds": 0 })).is_err());
        assert!(ServingSettings::default().merged_with(&serde_json::json!({ "unknown": 2 })).is_err());
        let s = ServingSettings::default().merged_with(&serde_json::json!({ "slots": 4 })).unwrap();
        assert_eq!((s.slots, s.context_tokens(8192)), (4, 8192));
        assert!(ServingSettings::default().merged_with(&serde_json::json!({ "slots": 0 })).is_err());
        assert!(ServingSettings::default().merged_with(&serde_json::json!({ "slots": 257 })).is_err());
        let s = ServingSettings::default().merged_with(&serde_json::json!({ "slots": 4, "ctx_per_slot": 2048 })).unwrap();
        assert_eq!(s.context_tokens(8192), 8192);
        // A model runs inside the server unless isolation is switched on
        let s = ServingSettings::default();
        assert_eq!((s.isolate_models, s.crash_limit, s.crash_pause_seconds), (false, 3, 60));
        let s = s.merged_with(&serde_json::json!({ "isolate_models": true, "crash_limit": 0 })).unwrap();
        assert_eq!((s.isolate_models, s.crash_limit), (true, 0));
        assert_eq!(s.max_unread_bytes, 1024 * 1024);
        assert_eq!(s.merged_with(&serde_json::json!({ "max_unread_bytes": 0 })).unwrap().max_unread_bytes, 0);
        // One slot and no per-slot size: the planned context, as before slots
        assert_eq!(ServingSettings::default().context_tokens(4096), 4096);
        assert_eq!(AuthSettings::default().merged_with(&serde_json::json!({ "max_api_keys": 50 })).unwrap().max_api_keys, 50);
        assert!(AuthSettings::default().merged_with(&serde_json::json!({ "max_api_keys": 0 })).is_err());
        // New auth settings keep today's behaviour by default
        let auth = AuthSettings::default();
        assert_eq!((auth.key_storage, auth.app_access, auth.rate_limit.enabled), (KeyStorage::Plain, true, false));
        let patch = serde_json::json!({ "key_storage": "hash", "rate_limit": { "enabled": true, "limits": [
            { "max_requests": 60, "window_seconds": 60 }, { "max_requests": 5000, "window_seconds": 86400 } ] } });
        let auth = auth.merged_with(&patch).unwrap();
        assert_eq!((auth.key_storage, auth.rate_limit.enabled, auth.rate_limit.limits.len()), (KeyStorage::Hash, true, 2));
        assert!(AuthSettings::default().merged_with(&serde_json::json!({ "key_storage": "other" })).is_err());
        let zero = serde_json::json!({ "rate_limit": { "limits": [{ "max_requests": 0, "window_seconds": 60 }] } });
        assert!(AuthSettings::default().merged_with(&zero).is_err());
        let kept = ArtifactSettings::default().merged_with(&serde_json::json!({ "keep_versions": 0 })).unwrap();
        assert_eq!((kept.keep_versions, kept.max_file_bytes()), (0, 25 * 1024 * 1024));
        for bad in [serde_json::json!({ "max_file_mb": 0 }), serde_json::json!({ "keep_versions": -1 }), serde_json::json!({ "days": 1 })] {
            assert!(ArtifactSettings::default().merged_with(&bad).is_err(), "{bad}");
        }
    }
}
