//! Users and organisations, and who may open a session.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/
//!   users/<user id>/user.json          id, name, created
//!   users/<user id>/memory/            the user's own notes
//!   orgs/<org id>/org.json             id, name, owner, members (user + role), created, deleting_after
//!   orgs/<org id>/AGENTS.md            rules for everything in the organisation
//!   orgs/<org id>/memory/  skills/
//! ```
//!
//! Users, organisations and sessions are separate lists. A session names its organisation and its
//! owner in its header; nothing is nested, so deleting an organisation never deletes sessions or
//! users in one step. Every user has a personal organisation `org_<user id>`, made with the user.
//!
//! The local install has one user, [`LOCAL_USER`]; the owner token is that user. Other callers
//! (named tokens) are their own users, so they never see the owner's sessions.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::SessionHeader;

/// The person at the machine
pub const LOCAL_USER: &str = "u_owner";
/// Days an organisation stays readable after `orgs.delete`, before its sessions are removed
pub const DELETE_AFTER_DAYS: i64 = 30;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub user: String,
    /// `admin` or `member`
    pub role: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Org {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub owner: String,
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub created: String,
    /// Set by `orgs.delete`: after this time (RFC 3339) the organisation and its sessions are removed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleting_after: Option<String>,
}

impl Org {
    pub fn role_of(&self, user: &str) -> Option<&str> {
        if self.owner == user {
            return Some("admin");
        }
        self.members.iter().find(|m| m.user == user).map(|m| m.role.as_str())
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A plain id: letters, digits, `_` and `-`, at most 64 characters
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The folder that holds `users/` and `orgs/`: the memory root, or a test's own folder
fn root() -> PathBuf {
    TEST_ROOT.with(|r| r.borrow().clone()).unwrap_or_else(super::memory_root)
}

thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn users_dir() -> PathBuf {
    root().join("users")
}

fn orgs_dir() -> PathBuf {
    root().join("orgs")
}

/// The folder of an organisation (its `AGENTS.md`, `memory/`, `skills/`)
pub fn org_dir(id: &str) -> PathBuf {
    orgs_dir().join(id)
}

/// The personal organisation of a user
pub fn personal_org(user: &str) -> String {
    format!("org_{user}")
}

fn write_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("folder")?)?;
    let temp = path.with_extension("json.part");
    std::fs::write(&temp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &PathBuf) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn user(id: &str) -> Option<User> {
    read_json(&users_dir().join(id).join("user.json"))
}

/// The user, made with its personal organisation the first time it is asked for
pub fn ensure_user(id: &str) -> Result<User> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    if let Some(user) = user(id) {
        return Ok(user);
    }
    let user = User { id: id.to_string(), name: if id == LOCAL_USER { "Owner".into() } else { id.to_string() }, created: now() };
    write_json(&users_dir().join(id).join("user.json"), &user)?;
    let personal = personal_org(id);
    if org(&personal).is_none() {
        save_org(&Org { id: personal, name: format!("{} (personal)", user.name), owner: id.to_string(), members: Vec::new(), created: now(), deleting_after: None })?;
    }
    Ok(user)
}

pub fn list_users() -> Vec<User> {
    let mut users: Vec<User> = std::fs::read_dir(users_dir()).into_iter().flatten().flatten().filter_map(|e| read_json(&e.path().join("user.json"))).collect();
    users.sort_by(|a, b| a.id.cmp(&b.id));
    users
}

pub fn org(id: &str) -> Option<Org> {
    if !valid_id(id) {
        return None;
    }
    read_json(&org_dir(id).join("org.json"))
}

pub fn save_org(org: &Org) -> Result<()> {
    anyhow::ensure!(valid_id(&org.id), "not an organisation id: {}", org.id);
    write_json(&org_dir(&org.id).join("org.json"), org)
}

/// Organisations the user owns or is a member of
pub fn orgs_of(user: &str) -> Vec<Org> {
    let mut orgs: Vec<Org> = std::fs::read_dir(orgs_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_json::<Org>(&e.path().join("org.json")))
        .filter(|o| o.role_of(user).is_some())
        .collect();
    orgs.sort_by(|a, b| a.id.cmp(&b.id));
    orgs
}

/// The organisation of a session (its personal organisation when it names none)
pub fn org_of(header: &SessionHeader) -> String {
    header.org_id.clone().unwrap_or_else(|| personal_org(owner_of(header)))
}

/// The owner of a session (the local user when it names none)
pub fn owner_of(header: &SessionHeader) -> &str {
    header.owner.as_deref().unwrap_or(LOCAL_USER)
}

/// Whether `user` may open the session: its owner; a listed member when shared with members; any
/// member of its organisation when shared with the organisation; an admin of its organisation
pub fn may_open(header: &SessionHeader, user: &str) -> bool {
    if owner_of(header) == user {
        return true;
    }
    let org = org(&org_of(header));
    let role = org.as_ref().and_then(|o| o.role_of(user));
    if role == Some("admin") {
        return true;
    }
    match header.share.as_deref() {
        Some("members") => header.members.iter().any(|m| m == user),
        Some("org") => role.is_some(),
        _ => false,
    }
}

/// Whether `user` may change who owns or sees the session: its owner or an admin of its organisation
pub fn may_manage(header: &SessionHeader, user: &str) -> bool {
    owner_of(header) == user || org(&org_of(header)).is_some_and(|o| o.role_of(user) == Some("admin"))
}

/// Marks an organisation for deletion `DELETE_AFTER_DAYS` from now; its sessions stay until then
pub fn mark_deleting(id: &str) -> Result<Org> {
    let mut org = org(id).with_context(|| format!("no organisation {id}"))?;
    let after = chrono::Utc::now() + chrono::Duration::days(DELETE_AFTER_DAYS);
    org.deleting_after = Some(after.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    save_org(&org)?;
    Ok(org)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(owner: Option<&str>, org: Option<&str>, share: Option<&str>, members: &[&str]) -> SessionHeader {
        SessionHeader {
            id: "s".into(),
            owner: owner.map(str::to_string),
            org_id: org.map(str::to_string),
            share: share.map(str::to_string),
            members: members.iter().map(|m| m.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn test_who_may_open_a_session() {
        let home = std::env::temp_dir().join(format!("cluaiz-directory-test-{}", uuid::Uuid::new_v4().simple()));
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(home.clone()));
        ensure_user("u_ravi").unwrap();
        ensure_user("u_sita").unwrap();
        ensure_user("u_john").unwrap();
        save_org(&Org {
            id: "org_acme".into(),
            name: "Acme".into(),
            owner: "u_ravi".into(),
            members: vec![Member { user: "u_sita".into(), role: "member".into() }],
            created: now(),
            deleting_after: None,
        })
        .unwrap();

        // Owner only (default): another member of the org cannot open it, the org admin can
        let private = header(Some("u_sita"), Some("org_acme"), None, &[]);
        assert!(may_open(&private, "u_sita"));
        assert!(may_open(&private, "u_ravi"));
        assert!(!may_open(&private, "u_john"));
        // Shared with listed members
        let members = header(Some("u_ravi"), Some("org_acme"), Some("members"), &["u_john"]);
        assert!(may_open(&members, "u_john"));
        assert!(!may_open(&header(Some("u_ravi"), Some("org_acme"), Some("members"), &[]), "u_sita"));
        // Shared with the org: members yes, outsiders no
        let org_wide = header(Some("u_ravi"), Some("org_acme"), Some("org"), &[]);
        assert!(may_open(&org_wide, "u_sita"));
        assert!(!may_open(&org_wide, "u_john"));
        // A session that names no owner is the local user's, in their personal org
        let old = header(None, None, None, &[]);
        assert!(may_open(&old, LOCAL_USER));
        assert!(!may_open(&old, "u_sita"));
        assert_eq!(org_of(&old), "org_u_owner");
        // Personal orgs were made; orgs_of lists membership
        assert!(org("org_u_sita").is_some());
        assert_eq!(orgs_of("u_sita").iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["org_acme", "org_u_sita"]);
        // Deleting marks, nothing is removed
        let marked = mark_deleting("org_acme").unwrap();
        assert!(marked.deleting_after.is_some() && org("org_acme").is_some());
        let _ = std::fs::remove_dir_all(home);
    }
}
