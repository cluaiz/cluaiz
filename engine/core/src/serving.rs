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
}

/// Most slots one context may hold (llama.cpp's `LLAMA_MAX_SEQ`)
pub const MAX_SLOTS: u32 = 256;

impl Default for ServingSettings {
    fn default() -> Self {
        Self { max_queued: 64, per_org_max_queued: 16, queue_timeout_seconds: 60, slots: 1, ctx_per_slot: 0 }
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
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self { max_api_keys: 5, oidc: OidcSettings::default() }
    }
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

/// `base` with the top-level fields of `patch` replaced
fn merge_flat<T: Serialize + serde::de::DeserializeOwned>(base: &T, patch: &serde_json::Map<String, serde_json::Value>) -> Result<T, String> {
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
        // One slot and no per-slot size: the planned context, as before slots
        assert_eq!(ServingSettings::default().context_tokens(4096), 4096);
        assert_eq!(AuthSettings::default().merged_with(&serde_json::json!({ "max_api_keys": 50 })).unwrap().max_api_keys, 50);
        assert!(AuthSettings::default().merged_with(&serde_json::json!({ "max_api_keys": 0 })).is_err());
    }
}
