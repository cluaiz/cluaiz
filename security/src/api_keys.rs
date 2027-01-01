//! API keys in `permission.json` (`api_auth`): how a key is stored (plain or SHA-256, setting
//! `auth.key_storage`), its expiry, where it may be used (`sources`), what it may call (`scopes`,
//! `groups`) and its own request limit. The checks run in `api/src/auth.rs`.

use chrono::{DateTime, Utc};
use cluaiz_core::{KeyStorage, RateWindow};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Every generated key starts with this
pub const KEY_PREFIX: &str = "sk-cluaiz-";

/// Expiry choices `tokens.create` accepts as `expires_in_days` (a custom date goes in `expires_at`)
pub const EXPIRY_DAYS: [u32; 3] = [7, 30, 90];

/// Where a key may be used from
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum KeySources {
    /// From any address the Engine listens on (today's behaviour)
    #[default]
    Any,
    /// Only from this machine (a loopback address, or the local native pipe)
    Loopback,
}

/// One API key and the user it signs in. Exactly one of `token` (stored
/// plain) and `hash` (lowercase hex SHA-256 of the key) is set.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ApiToken {
    /// 1 to 40 letters, digits, `-` or `_`; unique among the keys
    pub name: String,
    /// The user's id, made with the user; several keys may name one user. Read it with [`ApiToken::user_id`]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    /// What a person sees of the key: the prefix and the last 4 characters
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// RFC 3339; absent for keys made before this field existed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// RFC 3339; absent: the key does not expire
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub sources: KeySources,
    /// CEP scopes the key may use (`read`, `write`, `exec`, `admin`); empty: all of them
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// CEP method groups the key may call (the part of a method name before the dot); empty: all
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// The key's own limits; they replace `auth.rate_limit.limits` for this key and apply even while
    /// `auth.rate_limit.enabled` is off. Absent: the global limits (when on)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limits: Option<Vec<RateWindow>>,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Lowercase hex SHA-256 of a key
pub fn hash_key(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// `sk-cluaiz-…abcd`: the prefix and the last 4 characters
pub fn hint_of(key: &str) -> String {
    let key = key.trim();
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{KEY_PREFIX}…{tail}")
}

/// Compares two byte strings without stopping at the first difference
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Reads `expires_at` as RFC 3339, or a date `YYYY-MM-DD` (the end of that day, UTC)
pub fn parse_expiry(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Some(time.with_timezone(&Utc));
    }
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?.and_hms_opt(23, 59, 59).map(|t| t.and_utc())
}

impl ApiToken {
    /// A new key record; the key is stored as `storage` says
    pub fn new(name: &str, key: &str, storage: KeyStorage, now: DateTime<Utc>) -> Self {
        let (token, hash) = match storage {
            KeyStorage::Plain => (Some(key.to_string()), None),
            KeyStorage::Hash => (None, Some(hash_key(key))),
        };
        Self {
            name: name.to_string(),
            user: None,
            token,
            hash,
            hint: hint_of(key),
            created_at: Some(now.to_rfc3339()),
            expires_at: None,
            sources: KeySources::Any,
            scopes: Vec::new(),
            groups: Vec::new(),
            rate_limits: None,
        }
    }

    /// The user the key signs in: the one place that says so
    pub fn user_id(&self) -> String {
        // A key saved without its user is the one its name stood for
        self.user.clone().unwrap_or_else(|| format!("u_token_{}", self.name.replace(|c: char| !c.is_ascii_alphanumeric(), "_")))
    }

    /// The hint, also for a plain key saved before hints existed
    pub fn shown_hint(&self) -> String {
        match (&self.token, self.hint.is_empty()) {
            (Some(token), true) => hint_of(token),
            _ => self.hint.clone(),
        }
    }

    /// Whether the key is past its `expires_at`. A date that cannot be read counts as expired, so a
    /// broken value never makes a key live forever.
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        match &self.expires_at {
            None => false,
            Some(text) => parse_expiry(text).is_none_or(|at| now >= at),
        }
    }

    /// Whether `presented` (whose hash is `presented_hash`) is this key, in constant time
    fn matches(&self, presented: &str, presented_hash: &str) -> bool {
        match (&self.hash, &self.token) {
            (Some(hash), _) => constant_time_eq(hash.as_bytes(), presented_hash.as_bytes()),
            (None, Some(token)) => constant_time_eq(token.trim().as_bytes(), presented.as_bytes()),
            (None, None) => false,
        }
    }

    /// Replaces a plain key by its hash and hint; true when something changed
    pub fn hash_in_place(&mut self) -> bool {
        let Some(token) = self.token.take() else { return false };
        self.hint = hint_of(&token);
        self.hash = Some(hash_key(token.trim()));
        true
    }

    /// The key as `tokens.list` shows it: never the key or its hash
    pub fn public(&self, last_used_at: Option<&str>, now: DateTime<Utc>) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "user": self.user_id(),
            "hint": self.shown_hint(),
            "stored": if self.hash.is_some() { "hash" } else { "plain" },
            "created_at": self.created_at,
            "expires_at": self.expires_at,
            "expired": self.is_expired(now),
            "last_used_at": last_used_at,
            "sources": self.sources,
            "scopes": self.scopes,
            "groups": self.groups,
            "rate_limits": self.rate_limits,
        })
    }
}

#[derive(Debug, Default, Serialize, Deserialize, Clone)]
pub struct ApiAuth {
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub tokens: Vec<ApiToken>,
    /// Open invitations to organisations (`invites.*`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invites: Vec<crate::invites::Invite>,
}

impl ApiAuth {
    /// The login switch and the keys as `config.get` shows them: the stored record without the key
    /// and without its hash. Invitations are shown by `invites.list` only
    pub fn shown(&self) -> Self {
        let hide = |key: &ApiToken| ApiToken { token: None, hash: None, hint: key.shown_hint(), ..key.clone() };
        Self { required: self.required, tokens: self.tokens.iter().map(hide).collect(), invites: Vec::new() }
    }

    /// Reads the switch from an `api_auth` settings patch. Keys are made, replaced and removed only by
    /// `tokens.*`, so a patch never changes them: `tokens` may be sent back as it was read, and any
    /// other list is an error.
    pub fn switch_of(&self, patch: &serde_json::Value) -> Result<Option<bool>, String> {
        let fields = patch.as_object().ok_or("api_auth must be an object")?;
        if let Some(unknown) = fields.keys().find(|name| !matches!(name.as_str(), "required" | "tokens")) {
            return Err(format!("api_auth has no field '{unknown}'"));
        }
        if let Some(sent) = fields.get("tokens") {
            let same = |keys: &[ApiToken]| serde_json::to_value(keys).is_ok_and(|keys| keys == *sent);
            if !same(&self.tokens) && !same(&self.shown().tokens) {
                return Err("api_auth.tokens cannot be changed here; use tokens.create, tokens.rotate and tokens.revoke".into());
            }
        }
        match fields.get("required") {
            None => Ok(None),
            Some(value) => value.as_bool().map(Some).ok_or_else(|| "api_auth.required must be true or false".into()),
        }
    }

    pub fn generate_token() -> String {
        format!("{KEY_PREFIX}{}", uuid::Uuid::new_v4().simple())
    }

    /// Whether `name` can name a key: 1 to 40 letters, digits, `-` or `_`
    pub fn valid_name(name: &str) -> bool {
        (1..=40).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// The first free name of the form `key<N>`
    pub fn next_name(&self) -> String {
        (1..).map(|n| format!("key{n}")).find(|name| self.tokens.iter().all(|t| &t.name != name)).unwrap_or_default()
    }

    /// Whether a new key may have this name: it must be valid and unused
    pub fn free(&self, name: &str) -> Result<(), &'static str> {
        if !Self::valid_name(name) {
            return Err("A key name is 1 to 40 letters, digits, - or _");
        }
        if self.tokens.iter().any(|t| t.name == name) {
            return Err("A key with this name exists already");
        }
        Ok(())
    }

    /// Adds a key; see [`Self::free`]
    pub fn add(&mut self, token: ApiToken) -> Result<(), &'static str> {
        self.free(&token.name)?;
        self.tokens.push(token);
        Ok(())
    }

    /// The key record `presented` belongs to. Every stored key is compared, in constant time each, so
    /// the time taken does not say which key nearly matched.
    pub fn find(&self, presented: &str) -> Option<&ApiToken> {
        let presented = presented.trim();
        let presented_hash = hash_key(presented);
        let mut found = None;
        for token in &self.tokens {
            if token.matches(presented, &presented_hash) && found.is_none() {
                found = Some(token);
            }
        }
        found
    }

    /// The name of the key `presented`
    pub fn name_of(&self, presented: &str) -> Option<&str> {
        self.find(presented).map(|t| t.name.as_str())
    }

    /// Drops records that hold neither a usable plain key nor a SHA-256 hash
    pub fn sanitize_tokens(&mut self) {
        self.tokens.retain(|t| match (&t.token, &t.hash) {
            (_, Some(hash)) => hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()),
            (Some(token), None) => {
                let trimmed = token.trim();
                trimmed != KEY_PREFIX && trimmed.len() > 10
            }
            (None, None) => false,
        });
    }

    /// Hashes every plain key (`auth.key_storage` switched to `hash`); returns how many changed
    pub fn hash_all(&mut self) -> usize {
        self.tokens.iter_mut().map(|t| t.hash_in_place()).filter(|changed| *changed).count()
    }

    /// The position of a key named by its position (from 1), its name, the key itself or its hint
    /// (`sk-…abcd`, `sk-****abcd`: at least 4 visible trailing characters)
    pub fn position(&self, target: &str) -> Result<usize, &'static str> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err("Target token identifier cannot be empty");
        }
        if let Ok(idx) = trimmed.parse::<usize>() {
            return if idx >= 1 && idx <= self.tokens.len() { Ok(idx - 1) } else { Err("Token index out of range") };
        }
        if let Some(pos) = self.tokens.iter().position(|t| t.name == trimmed) {
            return Ok(pos);
        }
        if let Some(found) = self.find(trimmed) {
            return Ok(self.tokens.iter().position(|t| std::ptr::eq(t, found)).unwrap_or(0));
        }
        if let Some((idx, ch)) = trimmed.char_indices().rfind(|(_, c)| matches!(c, '•' | '*' | '…')) {
            let suffix = &trimmed[idx + ch.len_utf8()..];
            if suffix.len() < 4 {
                return Err("Masked token must have at least 4 visible trailing characters");
            }
            let matching: Vec<usize> =
                self.tokens.iter().enumerate().filter(|(_, t)| t.shown_hint().ends_with(suffix)).map(|(i, _)| i).collect();
            return match matching.as_slice() {
                [] => Err("No token matches the provided masked suffix"),
                [one] => Ok(*one),
                _ => Err("Multiple tokens match this masked suffix. Use index or name instead."),
            };
        }
        Err("Token not found")
    }

    /// Removes a key (see [`Self::position`]) and returns its record
    pub fn remove_token(&mut self, target: &str) -> Result<ApiToken, &'static str> {
        let pos = self.position(target)?;
        let removed = self.tokens.remove(pos);
        self.sanitize_tokens();
        Ok(removed)
    }
}

#[cfg(test)]
#[path = "api_keys_tests.rs"]
mod tests;
