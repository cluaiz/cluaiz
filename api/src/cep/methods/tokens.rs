//! `tokens.*`: the API keys in permission.json. Keys and auth on/off are the user's settings;
//! these methods never turn auth on or off. Each key has a name and signs in the user it
//! names: a new one, or one that has a key already. Only the owner manages keys.
//!
//! `auth.key_storage` decides how a new key is kept: `plain` (default; `tokens.show` can show it again)
//! or `hash` (only its SHA-256 and a hint; the key is in the `tokens.create` / `tokens.rotate` reply
//! once and never again).

use crate::cep::CallCtx;
use cluaiz_agents::memory::directory;
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use cluaiz_core::{KeyStorage, RateWindow, Settings};
use cluaiz_security::api_keys::{parse_expiry, ApiAuth, ApiToken, KeySources, EXPIRY_DAYS};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

/// One limit: at most `max_requests` per window of `window_seconds`
#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Window {
    max_requests: u64,
    window_seconds: u64,
}

/// Where and how a key may be used; every field optional
#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
struct KeyRules {
    /// Days until the key expires: 7, 30 or 90. Default: no expiry
    #[serde(default)]
    expires_in_days: Option<u32>,
    /// Or a custom expiry: RFC 3339, or a date YYYY-MM-DD (the end of that day, UTC); must be in the future
    #[serde(default)]
    expires_at: Option<String>,
    /// `any` (default, from every address the Engine listens on) or `loopback` (only from this machine)
    #[serde(default)]
    sources: Option<String>,
    /// CEP scopes the key may use: read, write, exec, admin. Default: all
    #[serde(default)]
    scopes: Option<Vec<String>>,
    /// CEP method groups the key may call, e.g. ["models", "sessions"]. Default: all
    #[serde(default)]
    groups: Option<Vec<String>>,
    /// The key's own limits, e.g. [{"max_requests": 60, "window_seconds": 60}]; replace `auth.rate_limit.limits`
    #[serde(default)]
    rate_limits: Option<Vec<Window>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    /// The key's name: 1 to 40 letters, digits, - or _, unique. Default: the first free `key<N>`
    #[serde(default)]
    name: Option<String>,
    /// The user the key signs in: the `user` of another key, or an id of `users.list`. Default: a new user
    #[serde(default)]
    user: Option<String>,
    #[serde(flatten)]
    rules: KeyRules,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Target {
    /// The key's name, the key itself, or its hint (at least 4 visible trailing characters)
    #[serde(default)]
    token: Option<String>,
    /// Or its position in `tokens.list`, from 1
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rotate {
    /// The key's name, or its hint
    #[serde(default)]
    token: Option<String>,
    /// Or its position in `tokens.list`, from 1
    #[serde(default)]
    index: Option<usize>,
    /// A new expiry; default: the same lifetime as before, counted from now
    #[serde(default)]
    expires_in_days: Option<u32>,
    /// Or a custom expiry: RFC 3339, or a date YYYY-MM-DD (the end of that day, UTC); must be in the future. Not together with `expires_in_days`
    #[serde(default)]
    expires_at: Option<String>,
}

fn bad(message: impl Into<String>) -> CepError {
    CepError::invalid_params(message, Vec::new(), Some(json!({ "name": "ci-bot", "expires_in_days": 30 })))
}

/// The expiry of `expires_in_days` or `expires_at`; `Ok(None)`: no expiry
fn expiry(days: Option<u32>, at: Option<&str>, now: chrono::DateTime<chrono::Utc>) -> Result<Option<String>, CepError> {
    match (days, at) {
        (Some(_), Some(_)) => Err(bad("Send expires_in_days or expires_at, not both")),
        (Some(days), None) if EXPIRY_DAYS.contains(&days) => Ok(Some((now + chrono::Duration::days(i64::from(days))).to_rfc3339())),
        (Some(_), None) => Err(bad("expires_in_days must be 7, 30 or 90 (or send expires_at)")),
        (None, Some(text)) => match parse_expiry(text) {
            Some(at) if at > now => Ok(Some(at.to_rfc3339())),
            Some(_) => Err(bad("expires_at must be in the future")),
            None => Err(bad("expires_at must be RFC 3339 or YYYY-MM-DD")),
        },
        (None, None) => Ok(None),
    }
}

fn apply(rules: KeyRules, key: &mut ApiToken, now: chrono::DateTime<chrono::Utc>) -> Result<(), CepError> {
    key.expires_at = expiry(rules.expires_in_days, rules.expires_at.as_deref(), now)?;
    key.sources = match rules.sources.as_deref() {
        None | Some("any") => KeySources::Any,
        Some("loopback") => KeySources::Loopback,
        Some(_) => return Err(bad("sources must be any or loopback")),
    };
    let scopes = rules.scopes.unwrap_or_default();
    let names: Vec<&str> = Scope::ALL.iter().map(|s| s.name()).collect();
    if let Some(wrong) = scopes.iter().find(|s| !names.contains(&s.as_str())) {
        return Err(bad(format!("scope '{wrong}' is not one of: {}", names.join(", "))));
    }
    key.scopes = scopes;
    let groups = rules.groups.unwrap_or_default();
    if let Some(wrong) = groups.iter().find(|g| g.is_empty() || !g.chars().all(|c| c.is_ascii_lowercase() || c == '_')) {
        return Err(bad(format!("group '{wrong}' is not a CEP method group name")));
    }
    key.groups = groups;
    let limits: Option<Vec<RateWindow>> = rules.rate_limits.map(|l| l.into_iter().map(|w| RateWindow { max_requests: w.max_requests, window_seconds: w.window_seconds }).collect());
    if let Some(limits) = &limits {
        cluaiz_core::check_windows(limits).map_err(bad)?;
    }
    key.rate_limits = limits;
    Ok(())
}

/// The keys as clients see them: never a key or a hash
fn keys(auth: &ApiAuth) -> Value {
    let settings = Settings::current().auth;
    let used = cluaiz_security::key_usage::all();
    let now = chrono::Utc::now();
    let tokens: Vec<Value> = auth
        .tokens
        .iter()
        .map(|t| {
            let mut shown = t.public(used.get(&t.name).map(String::as_str), now);
            shown["limits"] = json!(crate::auth_guard::key_windows(&settings, t));
            shown
        })
        .collect();
    json!({ "tokens": tokens, "api_auth_required": auth.required, "key_storage": settings.key_storage })
}

/// The user of a new key: `wanted`, which must be known and not the owner, or a new one of the key's name
async fn user_for(wanted: Option<String>, name: &str, auth: &ApiAuth) -> Result<String, CepError> {
    auth.free(name).map_err(bad)?;
    let has_key = wanted.as_ref().is_some_and(|user| auth.tokens.iter().any(|key| key.user_id() == *user));
    let name = name.to_string();
    let found = tokio::task::spawn_blocking(move || match wanted {
        Some(user) if user == directory::LOCAL_USER => Ok(None),
        Some(user) => Ok((has_key || directory::user(&user)?.is_some()).then_some(user)),
        None => directory::new_user(&name).map(|user| Some(user.id)),
    });
    let found = found.await.map_err(|_| CepError::internal("tokens"))?;
    let found = found.map_err(|e: anyhow::Error| CepError::unavailable("store_unavailable", format!("{e:#}")))?;
    found.ok_or_else(|| bad("`user` is the user of another key or an id of users.list, and not the owner"))
}

pub(super) fn save_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("settings_not_saved", format!("permission.json could not be saved: {e}"))
}

fn target_of(index: Option<usize>, token: Option<String>) -> Result<String, CepError> {
    match (index, token) {
        (Some(index), _) => Ok(index.to_string()),
        (None, Some(token)) => Ok(token.trim().to_string()),
        (None, None) => Err(CepError::invalid_params("Send `token` or `index`", Vec::new(), Some(json!({ "token": "ci-bot" })))),
    }
}

const SHOWN: &str = r#"{ "name": "ci-bot", "user": "u_3f9ac01d5e7b2468", "hint": "sk-cluaiz-…9a1f", "stored": "hash", "created_at": "2026-12-06T10:00:00+00:00", "expires_at": null, "expired": false, "last_used_at": null, "sources": "any", "scopes": [], "groups": [], "rate_limits": null, "limits": [] }"#;

fn shown() -> Value {
    serde_json::from_str(SHOWN).unwrap_or_default()
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "tokens.list",
            Meta::new(Scope::Admin, "The API keys (name, user, hint, created, expiry, last use, sources, scopes, groups, limits with remaining requests and reset time); never a key itself").owner_only().no_mcp().example(
                json!({}),
                json!({ "tokens": [shown()], "api_auth_required": false, "key_storage": "hash" }),
            ),
            |ctx: CallCtx, _: Call, _: NoParams| async move { Ok(keys(&ctx.state.permission_schema.read().await.api_auth)) },
        )
        .add(
            "tokens.create",
            Meta::new(Scope::Admin, "Makes a new named API key (at most `auth.max_api_keys`, default 5) with an optional expiry, sources, scopes, groups and limits; the key is in this reply")
                .owner_only()
                .no_mcp()
                .idempotent(false)
                .error(-32005, "token_limit", "There are `auth.max_api_keys` keys already: revoke one first or raise the setting")
                .error(-32602, "invalid_params", "The name, user, expiry, sources, a scope, a group or a limit is not valid")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(
                json!({ "name": "ci-bot", "expires_in_days": 30, "sources": "loopback", "scopes": ["read"] }),
                json!({ "token": "sk-cluaiz-1f0c…", "name": "ci-bot", "user": "u_3f9ac01d5e7b2468", "tokens": [shown()], "api_auth_required": false, "key_storage": "hash" }),
            ),
            |ctx: CallCtx, _: Call, p: Create| async move {
                // Held to the end: two changes at once would lose one of them
                let mut held = ctx.state.permission_schema.write().await;
                let mut schema = held.clone();
                let settings = Settings::current().auth;
                if schema.api_auth.tokens.len() >= settings.max_api_keys {
                    return Err(CepError::conflict("token_limit", format!("At most {} API keys (setting auth.max_api_keys); revoke one first", settings.max_api_keys)));
                }
                let token = ApiAuth::generate_token();
                let name = p.name.map(|n| n.trim().to_string()).unwrap_or_else(|| schema.api_auth.next_name());
                let now = chrono::Utc::now();
                let mut key = ApiToken::new(&name, &token, settings.key_storage, now);
                apply(p.rules, &mut key, now)?;
                let user = user_for(p.user, &name, &schema.api_auth).await?;
                key.user = Some(user.clone());
                schema.api_auth.add(key).map_err(bad)?;
                schema.api_auth.sanitize_tokens();
                schema.save().map_err(save_error)?;
                let mut reply = keys(&schema.api_auth);
                reply["token"] = json!(token);
                reply["user"] = json!(user);
                reply["name"] = json!(name);
                *held = schema;
                Ok(reply)
            },
        )
        .add(
            "tokens.show",
            Meta::new(Scope::Admin, "The full key of a key stored plain (`auth.key_storage` = plain); a hashed key cannot be shown. Audited")
                .owner_only()
                .no_mcp()
                .error(-32602, "invalid_params", "Neither `token` nor `index` was sent")
                .error(-32004, "token_not_found", "No key matches")
                .error(-32005, "key_hashed", "The key is stored as a hash: it cannot be shown again; rotate it for a new key")
                .example(json!({ "token": "ci-bot" }), json!({ "name": "ci-bot", "token": "sk-cluaiz-1f0c…" })),
            |ctx: CallCtx, _: Call, p: Target| async move {
                let target = target_of(p.index, p.token)?;
                let schema = ctx.state.permission_schema.read().await;
                let pos = schema.api_auth.position(&target).map_err(|e| CepError::not_found("token_not_found", e))?;
                let key = &schema.api_auth.tokens[pos];
                match &key.token {
                    Some(token) => Ok(json!({ "name": key.name, "token": token })),
                    None => Err(CepError::conflict("key_hashed", format!("Key '{}' is stored as a hash and cannot be shown again; use tokens.rotate for a new key", key.name))),
                }
            },
        )
        .add(
            "tokens.rotate",
            Meta::new(Scope::Admin, "Replaces a key with a new one under the same name and rules; the old key stops working at once. The new key is in this reply")
                .owner_only()
                .no_mcp()
                .idempotent(false)
                .error(-32602, "invalid_params", "Neither `token` nor `index` was sent, or the expiry is not valid")
                .error(-32004, "token_not_found", "No key matches")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "token": "ci-bot" }), json!({ "token": "sk-cluaiz-77e2…", "name": "ci-bot", "tokens": [shown()], "api_auth_required": false, "key_storage": "hash" })),
            |ctx: CallCtx, _: Call, p: Rotate| async move {
                let target = target_of(p.index, p.token)?;
                // Held to the end: two changes at once would lose one of them
                let mut held = ctx.state.permission_schema.write().await;
                let mut schema = held.clone();
                let pos = schema.api_auth.position(&target).map_err(|e| CepError::not_found("token_not_found", e))?;
                let now = chrono::Utc::now();
                let old = schema.api_auth.tokens[pos].clone();
                let token = ApiAuth::generate_token();
                let mut key = ApiToken::new(&old.name, &token, Settings::current().auth.key_storage, now);
                key.expires_at = match (p.expires_in_days, p.expires_at.as_deref()) {
                    (None, None) => {
                        // The same lifetime as before, from now
                        let start = old.created_at.as_deref().and_then(parse_expiry);
                        let end = old.expires_at.as_deref().and_then(parse_expiry);
                        match (start, end) {
                            (Some(start), Some(end)) if end > start => Some((now + (end - start)).to_rfc3339()),
                            (_, Some(_)) => Some((now + chrono::Duration::days(30)).to_rfc3339()),
                            _ => None,
                        }
                    }
                    (days, at) => expiry(days, at, now)?,
                };
                key.user = Some(old.user_id());
                key.sources = old.sources;
                key.scopes = old.scopes;
                key.groups = old.groups;
                key.rate_limits = old.rate_limits;
                schema.api_auth.tokens[pos] = key;
                schema.save().map_err(save_error)?;
                let mut reply = keys(&schema.api_auth);
                reply["token"] = json!(token);
                reply["name"] = json!(old.name);
                *held = schema;
                Ok(reply)
            },
        )
        .add(
            "tokens.revoke",
            Meta::new(Scope::Admin, "Removes an API key (by position, name, key or hint) without changing whether authentication is required")
                .owner_only()
                .no_mcp()
                .destructive()
                .error(-32602, "invalid_params", "Neither `token` nor `index` was sent")
                .error(-32004, "token_not_found", "No key matches `token`, or `index` is out of range")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "index": 1 }), json!({ "revoked": "ci-bot", "tokens": [], "api_auth_required": true, "key_storage": "hash" })),
            |ctx: CallCtx, _: Call, p: Target| async move {
                let target = target_of(p.index, p.token)?;
                // Held to the end: two changes at once would lose one of them
                let mut held = ctx.state.permission_schema.write().await;
                let mut schema = held.clone();
                let revoked = schema.api_auth.remove_token(&target).map_err(|e| CepError::not_found("token_not_found", e))?;
                schema.save().map_err(save_error)?;
                let mut reply = keys(&schema.api_auth);
                reply["revoked"] = json!(revoked.name);
                *held = schema;
                Ok(reply)
            },
        );
}

/// `auth.key_storage` changed from `before` to `after`: plain to hash converts the stored keys now,
/// after a backup of permission.json; hash to plain cannot bring keys back. Returns the note for the
/// `config.set` reply.
pub async fn key_storage_switched(ctx: &CallCtx, before: KeyStorage, after: KeyStorage) -> Result<Option<String>, CepError> {
    match (before, after) {
        (KeyStorage::Plain, KeyStorage::Hash) => {
            let mut schema = ctx.state.permission_schema.write().await;
            let path = cluaiz_core::EnvironmentManager::current().config_dir().join("permission.json");
            let backup = path.with_extension(format!("json.bak-{}", chrono::Utc::now().format("%Y%m%dT%H%M%SZ")));
            if path.exists() {
                std::fs::copy(&path, &backup).map_err(|e| save_error(format!("backup {} not written: {e}", backup.display())))?;
            }
            let mut converted = schema.clone();
            let count = converted.api_auth.hash_all();
            converted.save().map_err(save_error)?;
            *schema = converted;
            Ok(Some(format!("{count} stored keys are now kept as SHA-256 hashes; they keep working but cannot be shown again. Backup of the file before: {}", backup.display())))
        }
        (KeyStorage::Hash, KeyStorage::Plain) => Ok(Some(
            "Keys already stored as hashes stay hashed (a hash cannot be turned back into a key); new and rotated keys are stored plain".to_string(),
        )),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_takes_7_30_90_days_or_a_future_date() {
        let now = parse_expiry("2026-12-06T00:00:00Z").unwrap();
        assert_eq!(expiry(None, None, now).unwrap(), None);
        assert!(expiry(Some(30), None, now).unwrap().unwrap().starts_with("2027-01-05"));
        assert!(expiry(Some(5), None, now).is_err());
        assert!(expiry(None, Some("2027-02-01"), now).unwrap().unwrap().starts_with("2027-02-01T23:59:59"));
        assert!(expiry(None, Some("2020-01-01"), now).is_err());
        assert!(expiry(Some(7), Some("2027-02-01"), now).is_err());
    }

    #[test]
    fn rules_check_sources_scopes_groups_and_limits() {
        let now = chrono::Utc::now();
        let mut key = ApiToken::new("a", "sk-cluaiz-test0000aaaa1111", KeyStorage::Hash, now);
        let rules = KeyRules { sources: Some("loopback".into()), scopes: Some(vec!["read".into()]), groups: Some(vec!["models".into()]), ..Default::default() };
        apply(rules, &mut key, now).unwrap();
        assert_eq!((key.sources, key.scopes.as_slice(), key.groups.as_slice()), (KeySources::Loopback, &["read".to_string()][..], &["models".to_string()][..]));
        assert!(apply(KeyRules { sources: Some("lan".into()), ..Default::default() }, &mut key, now).is_err());
        assert!(apply(KeyRules { scopes: Some(vec!["root".into()]), ..Default::default() }, &mut key, now).is_err());
        assert!(apply(KeyRules { groups: Some(vec!["Models.x".into()]), ..Default::default() }, &mut key, now).is_err());
        let zero = KeyRules { rate_limits: Some(vec![Window { max_requests: 0, window_seconds: 60 }]), ..Default::default() };
        assert!(apply(zero, &mut key, now).is_err());
    }
}
