//! Invitations to an organisation, kept beside the API keys in `permission.json` (`api_auth.invites`).
//! Only the SHA-256 of a code is stored, so the file never gives an invitation away. What a code opens
//! is decided in `api/src/auth.rs`; making, showing and accepting one in `api/src/cep/methods/invites.rs`.

use crate::api_keys::{constant_time_eq, hash_key, parse_expiry, ApiAuth, ApiToken};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Every invitation code starts with this, so that it is never taken for an API key
pub const INVITE_PREFIX: &str = "inv-cluaiz-";

/// One open invitation. It is removed when it is accepted or cancelled
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    /// Names the invitation in lists and for cancelling; it opens nothing
    pub id: String,
    /// Lowercase hex SHA-256 of the code
    pub hash: String,
    /// The prefix and the last 4 characters of the code
    pub hint: String,
    pub org: String,
    /// The role the person gets: `admin`, `member` or `viewer`
    pub role: String,
    /// The person's name, when the one who invites gave it
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The user who made it. It is good only while this user is an admin of the organisation
    pub created_by: String,
    /// Whether a person without a key may accept it and gets a user and a key
    #[serde(default)]
    pub new_user: bool,
    /// RFC 3339
    pub created_at: String,
    /// RFC 3339; an invitation always ends
    pub expires_at: String,
}

impl Invite {
    /// A date that cannot be read counts as past, as for a key
    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        parse_expiry(&self.expires_at).is_none_or(|at| now >= at)
    }

    /// The invitation as its organisation's admins see it: never the hash
    pub fn public(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "hint": self.hint,
            "org_id": self.org,
            "role": self.role,
            "name": self.name,
            "created_by": self.created_by,
            "new_user": self.new_user,
            "created_at": self.created_at,
            "expires_at": self.expires_at,
        })
    }
}

/// A new code and its hint
pub fn new_code() -> (String, String) {
    let secret = uuid::Uuid::new_v4().simple().to_string();
    (format!("{INVITE_PREFIX}{secret}"), format!("{INVITE_PREFIX}…{}", &secret[secret.len() - 4..]))
}

impl ApiAuth {
    /// The open invitation of the code `presented`. Every one is compared, in constant time each
    pub fn open_invite(&self, presented: &str, now: DateTime<Utc>) -> Option<&Invite> {
        let hash = hash_key(presented.trim());
        let found = self.invites.iter().fold(None, |found, invite| if constant_time_eq(invite.hash.as_bytes(), hash.as_bytes()) { Some(invite) } else { found });
        found.filter(|invite| !invite.is_expired(now))
    }

    /// The first free key name for a person: their name in the letters a key name may have
    pub fn name_for(&self, person: &str) -> String {
        let letters: String = person.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let name = letters.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
        let name: String = name.chars().take(32).collect();
        if name.is_empty() {
            return self.next_name();
        }
        let free = |name: &String| self.tokens.iter().all(|key: &ApiToken| key.name != *name);
        std::iter::once(name.clone()).chain((2..).map(|n| format!("{name}-{n}"))).find(free).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_core::KeyStorage;

    fn invite(code: &str, expires_at: &str) -> Invite {
        Invite {
            id: "inv_1".into(), hash: hash_key(code), hint: String::new(), org: "org_acme".into(), role: "member".into(), name: String::new(),
            created_by: "u_owner".into(), new_user: true, created_at: "2027-01-01T00:00:00Z".into(), expires_at: expires_at.into(),
        }
    }

    #[test]
    fn a_code_opens_only_its_own_invitation_until_it_ends() {
        let now = parse_expiry("2027-01-02T00:00:00Z").unwrap();
        let (code, hint) = new_code();
        assert!(code.starts_with(INVITE_PREFIX) && code.len() == INVITE_PREFIX.len() + 32);
        assert!(hint.ends_with(&code[code.len() - 4..]) && !hint.contains(&code[INVITE_PREFIX.len()..]));
        let auth = ApiAuth { invites: vec![invite("other", "2027-01-08T00:00:00Z"), invite(&code, "2027-01-08T00:00:00Z")], ..Default::default() };
        assert_eq!(auth.open_invite(&code, now), Some(&auth.invites[1]));
        assert!(auth.open_invite("", now).is_none() && auth.open_invite(&auth.invites[1].hash, now).is_none());
        assert!(auth.find(&code).is_none(), "a code is not a key");
        for past in ["2027-01-02T00:00:00Z", "2027-01-01T00:00:00Z", "", "soon"] {
            let auth = ApiAuth { invites: vec![invite(&code, past)], ..Default::default() };
            assert!(auth.open_invite(&code, now).is_none(), "{past}");
        }
    }

    #[test]
    fn the_file_and_the_settings_do_not_show_a_code() {
        let (code, _) = new_code();
        let auth = ApiAuth { invites: vec![invite(&code, "2027-01-08T00:00:00Z")], ..Default::default() };
        assert!(!serde_json::to_string(&auth).unwrap().contains(&code));
        assert!(!auth.invites[0].public().to_string().contains(&auth.invites[0].hash));
        assert!(auth.shown().invites.is_empty());
        assert_eq!(serde_json::to_value(auth.shown()).unwrap(), serde_json::json!({ "required": false, "tokens": [] }));
    }

    #[test]
    fn a_key_gets_the_persons_name_in_plain_letters() {
        let mut auth = ApiAuth::default();
        assert_eq!(auth.name_for("  Sita  Devi. "), "sita-devi");
        auth.tokens.push(ApiToken::new("sita-devi", "sk-cluaiz-test0000aaaa1111", KeyStorage::Hash, Utc::now()));
        assert_eq!(auth.name_for("Sita Devi"), "sita-devi-2");
        assert_eq!(auth.name_for("सीता"), "key1");
        assert!(auth.free(&auth.name_for(&"a".repeat(200))).is_ok());
    }
}
