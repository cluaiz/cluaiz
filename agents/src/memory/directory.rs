//! Users and organisations, and who may open a session.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/
//!   users/<user id>/user.json          id, name, created, active_org, picture and banner (their versions), joined
//!   users/<user id>/picture.webp  banner.webp   the images (or .png, .jpg)
//!   users/<user id>/memory/            the user's own notes
//!   orgs/<org id>/org.json             id, name, owner, members (user + role), about, created, deleting_after
//!   orgs/<org id>/logo.webp  banner.webp        its images (or .png, .jpg)
//! ```
//! The work of an organisation, with its instructions and teams, is in `organisations/` (`directory_home.rs`).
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

use super::{unreadable, SessionHeader};
use super::backends::records;
use cluaiz_core::later::saved;

/// The person at the machine
pub use cluaiz_security::LOCAL_USER;
/// Days an organisation stays readable after `orgs.delete` when its settings name no other number
pub const DEFAULT_DELETE_AFTER_DAYS: i64 = 30;
pub const MAX_RULES_BYTES: usize = 256 * 1024;
static ORG_FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Taken after `ORG_FILES` where both are held
static USER_FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[path = "directory_home.rs"]
mod home;
#[path = "directory_team.rs"]
mod team;
#[path = "directory_picture.rs"]
mod picture;
#[path = "directory_assistant.rs"]
mod assistant;
#[path = "directory_org.rs"]
mod organisation;
pub use assistant::{assistant_settings, set_assistant_settings, MAX_ASSISTANT_BYTES};
pub use home::{homes_root, make_home, make_homes, org_home, remove_left, org_projects, team_home, user_home};
pub use organisation::{change_org, forget_org, listed, OrgPicture};
pub use picture::{change_profile, may_see_picture, shows_picture, Profile, UserPicture};
pub use team::{is_team, Team};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub created: String,
    /// The organisation the user works in now (profile switch); new sessions go there. `None`: the
    /// personal organisation
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_org: Option<String>,
    /// Changes with every new picture; None: no picture. The picture itself is a record of its own
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// The same of the banner
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// What an App draws the banner from while there is no picture of it; the Engine only keeps it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_pattern: Option<String>,
    /// Organisations of others the user came into by their own act or by the Engine's owner. Their people see the
    /// user's picture ([`shows_picture`]); one that only added the user is not here
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joined: Vec<String>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

/// An organisation's own choices; every field has a default, an admin changes them with `orgs.update`
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OrgSettings {
    /// Days between `orgs.delete` and the removal (default 30; 0 removes at the next cleanup)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_after_days: Option<u32>,
    /// Who may open a new session of the organisation: `owner` (default), `members` or `org`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_share: Option<String>,
    /// Thinking in the organisation's voice calls; a value left out is the Engine's (`voice` in `config.get`)
    #[serde(default, skip_serializing_if = "cluaiz_core::OrgVoice::is_empty")]
    pub voice: cluaiz_core::OrgVoice,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl OrgSettings {
    /// Takes the choices of `new`; the fields of a later version stay as they were
    pub fn replace(&mut self, new: OrgSettings) {
        let (later, voice) = (std::mem::take(&mut self.later), std::mem::take(&mut self.voice.later));
        *self = OrgSettings { voice: cluaiz_core::OrgVoice { later: voice, ..new.voice }, later, ..new };
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub user: String,
    /// `admin`, `member` or `viewer` (the organisation's owner is `owner`, from `Org::owner`)
    pub role: String,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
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
    /// What the organisation does, in its own words
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Changes with every new logo; None: no logo ([`OrgPicture`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// The same of the banner
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    /// What an App draws the banner from while there is no picture of it; the Engine only keeps it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_pattern: Option<String>,
    /// Read from the team files (`directory_team.rs`); `org.json` does not hold them
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<Team>,
    /// Goes up with every change of a team
    #[serde(default)]
    pub teams_version: u64,
    /// Set by `orgs.delete`: after this time (RFC 3339) the organisation and its sessions are removed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleting_after: Option<String>,
    #[serde(default)]
    pub settings: OrgSettings,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl Member {
    pub fn new(user: impl Into<String>, role: impl Into<String>) -> Self {
        Self { user: user.into(), role: role.into(), later: Default::default() }
    }
}

/// The roles a member can be given; the organisation's owner is `owner`
pub const ROLES: [&str; 3] = ["admin", "member", "viewer"];

impl Org {
    /// `owner`, `admin`, `member`, `viewer`, or None for an outsider
    pub fn role_of(&self, user: &str) -> Option<&str> {
        if self.owner == user {
            return Some("owner");
        }
        self.members.iter().find(|m| m.user == user).map(|m| m.role.as_str())
    }

    /// The owner or an admin: manages members, keys and every session of the organisation
    pub fn is_admin(&self, user: &str) -> bool {
        matches!(self.role_of(user), Some("owner" | "admin"))
    }
}

/// A new id: a word for the kind and 16 random signs. It says nothing of what it names and never changes
pub(crate) fn new_id(kind: &str) -> String {
    format!("{kind}{}", &uuid::Uuid::new_v4().simple().to_string()[..16])
}

/// The id of a new organisation
pub fn new_org_id() -> String {
    new_id("org_")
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

/// The folder of a user (`user.json`, and its notes)
pub fn user_dir(id: &str) -> PathBuf {
    users_dir().join(id)
}

/// Where the record of an organisation is; its work is in `org_home`
pub fn org_dir(id: &str) -> PathBuf {
    orgs_dir().join(id)
}

/// The personal organisation of a user
pub fn personal_org(user: &str) -> String {
    format!("org_{user}")
}

/// Whether the id has the form of a personal organisation, also of a user that does not exist yet: every user id
/// begins with `u_`. Letter case is not looked at, as the folders of some systems do not know it either
pub fn is_personal_org(id: &str) -> bool {
    id.get(..6).is_some_and(|start| start.eq_ignore_ascii_case("org_u_"))
}

fn write_json<T: Serialize>(path: &PathBuf, value: &T) -> Result<()> {
    write_native_json(path, &saved(|| serde_json::to_string_pretty(value))?)
}

fn write_native_json(path: &PathBuf, body: &str) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("folder")?)?;
    Ok(super::write_whole(path, body.as_bytes())?)
}

fn read_primary<T: serde::de::DeserializeOwned>(kind: &str, id: &str, path: PathBuf) -> Result<Option<T>> {
    if records::default_files_primary()? { return unreadable::file(kind, id, &path); }
    records::get(kind, id)?.map(|body| unreadable::parse(kind, id, body.as_bytes())).transpose()
}

/// Every record that can be read
fn list_primary<T: serde::de::DeserializeOwned>(kind: &str, dir: PathBuf, file: &str) -> Result<Vec<T>> {
    if records::default_files_primary()? {
        let read = |entry: std::fs::DirEntry| unreadable::file(kind, &entry.file_name().to_string_lossy(), &entry.path().join(file)).ok().flatten();
        return Ok(std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(read).collect());
    }
    Ok(records::list_with_ids(kind)?.into_iter().filter_map(|(id, body)| unreadable::parse(kind, &id, body.as_bytes()).ok()).collect())
}

pub fn user(id: &str) -> Result<Option<User>> {
    if !valid_id(id) { return Ok(None); }
    read_primary("user", id, users_dir().join(id).join("user.json"))
}

/// A new user. The id is made here once: it says nothing about the person and is never given again
pub fn new_user(name: &str) -> Result<User> {
    let id = new_id("u_");
    save_user(&User { id: id.clone(), name: name.to_string(), created: now(), ..Default::default() })?;
    ensure_user(&id)
}

/// The user, made with its personal organisation the first time it is asked for
pub fn ensure_user(id: &str) -> Result<User> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    if let Some(user) = whole_user(id)? { return Ok(user); }
    // A new user's first requests come together: the defaults of one must not replace what another has saved
    let _write = USER_FILES.lock().unwrap_or_else(|error| error.into_inner());
    make_user(id)
}

/// The user, when their personal organisation is there too
fn whole_user(id: &str) -> Result<Option<User>> {
    let found = user(id)?;
    Ok(if found.is_some() && org(&personal_org(id))?.is_some() { found } else { None })
}

/// `ensure_user` for a caller that holds `USER_FILES`
fn make_user(id: &str) -> Result<User> {
    if let Some(user) = whole_user(id)? { return Ok(user); }
    let user = user(id)?.unwrap_or_else(|| User { id: id.to_string(), name: if id == LOCAL_USER { "Owner".into() } else { id.to_string() }, created: now(), ..Default::default() });
    save_user(&user)?;
    let personal = personal_org(id);
    if org(&personal)?.is_none() {
        save_org(&Org { id: personal, name: format!("{} (personal)", user.name), owner: id.to_string(), created: now(), ..Default::default() })?;
    }
    Ok(user)
}

/// Changes one user (made when new); two changes at the same time both stay
pub fn update_user(id: &str, change: impl FnOnce(&mut User)) -> Result<User> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    let _write = USER_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let mut user = make_user(id)?;
    change(&mut user);
    save_user(&user)?;
    Ok(user)
}

/// Records that the user came into the organisation by their own act or by the Engine's owner
pub fn note_joined(id: &str, org: &str) -> Result<()> {
    if org != personal_org(id) && !ensure_user(id)?.joined.iter().any(|known| known == org) {
        update_user(id, |user| if !user.joined.iter().any(|known| known == org) { user.joined.push(org.to_string()); })?;
    }
    Ok(())
}

pub fn save_user(user: &User) -> Result<()> {
    anyhow::ensure!(valid_id(&user.id), "not a user id: {}", user.id);
    super::backends::records::put("user", &user.id, &personal_org(&user.id), &saved(|| serde_json::to_string(user))?)?;
    write_json(&users_dir().join(&user.id).join("user.json"), user)?;
    Ok(())
}

/// The organisation new sessions of the user go to: the active one while the user is still in it,
/// else the personal one
pub fn working_org(user: &str) -> Result<String> {
    if let Some(active) = self::user(user)?.and_then(|u| u.active_org) {
        if self::org(&active)?.is_some_and(|o| o.role_of(user).is_some() && o.deleting_after.is_none()) { return Ok(active); }
    }
    Ok(personal_org(user))
}

pub fn list_users() -> Result<Vec<User>> {
    let mut users: Vec<User> = list_primary("user", users_dir(), "user.json")?;
    users.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(users)
}

pub fn org(id: &str) -> Result<Option<Org>> {
    if !valid_id(id) {
        return Ok(None);
    }
    filled(read_primary("org", id, org_dir(id).join("org.json"))?)
}

fn filled(org: Option<Org>) -> Result<Option<Org>> {
    org.map(|mut org| team::fill(&mut org).map(|()| org)).transpose()
}

/// Every organisation that can be read, with its teams
fn list_orgs() -> Result<Vec<Org>> {
    let mut orgs = list_primary::<Org>("org", orgs_dir(), "org.json")?;
    orgs.iter_mut().try_for_each(team::fill)?;
    Ok(orgs)
}

/// Every organisation that can be read but the personal ones
pub fn work_orgs() -> Result<Vec<Org>> {
    Ok(list_orgs()?.into_iter().filter(|org| !is_personal_org(&org.id)).collect())
}

/// The organisation with this team
pub fn org_of_team(team: &str) -> Result<Option<Org>> {
    Ok(work_orgs()?.into_iter().find(|org| org.teams.iter().any(|one| one.id == team)))
}

/// The record without what has its own files
fn org_body(org: &Org) -> Result<String> {
    let mut value = saved(|| serde_json::to_value(org))?;
    if let Some(fields) = value.as_object_mut() { fields.remove("teams"); }
    Ok(serde_json::to_string_pretty(&value)?)
}

pub fn save_org(org: &Org) -> Result<()> {
    anyhow::ensure!(valid_id(&org.id), "not an organisation id: {}", org.id);
    let mut org = org.clone();
    let before = match self::org(&org.id) {
        Err(error) if unreadable::is(&error) => None,
        found => found?,
    };
    // The number goes only up, also when the caller holds an older copy
    org.teams_version = org.teams_version.max(before.as_ref().map_or(0, |org| org.teams_version));
    team::save(&mut org, before.as_ref().map_or(&[], |org| &org.teams))?;
    let body = org_body(&org)?;
    super::backends::records::put("org", &org.id, &org.id, &body)?;
    write_native_json(&org_dir(&org.id).join("org.json"), &body)?;
    make_home(&org)
}

/// Explicit native-file records for offline copy; ignores configured primary and replicas.
/// All other writers, including other processes, must be stopped by the caller.
pub fn native_records(kind: &str) -> Result<Vec<(String, String, String)>> {
    anyhow::ensure!(matches!(kind, "user" | assistant::KIND | "org" | "org_rules" | team::KIND) || UserPicture::of_kind(kind).is_some() || OrgPicture::of_kind(kind).is_some(), "Not a directory record kind");
    if kind == team::KIND { return team::native(); }
    let of_user = kind.starts_with("user");
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let dir = if of_user { users_dir() } else { orgs_dir() };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut rows = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() { continue; }
        let id = entry.file_name().into_string().map_err(|_| anyhow::anyhow!("Invalid native directory id"))?;
        anyhow::ensure!(valid_id(&id), "Invalid native directory id");
        let metadata = entry.path().join(if of_user { "user.json" } else { "org.json" });
        let body = match std::fs::read_to_string(metadata) {
            Ok(body) => body,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        let org = if of_user {
            anyhow::ensure!(serde_json::from_str::<User>(&body)?.id == id, "Native user identity mismatch");
            personal_org(&id)
        } else {
            anyhow::ensure!(serde_json::from_str::<Org>(&body)?.id == id, "Native organisation identity mismatch");
            id.clone()
        };
        let body = if kind == "org_rules" {
            native_rules(&id)?
        } else if kind == assistant::KIND {
            let Some(text) = assistant::native(&id)? else { continue };
            text
        } else if let Some(which) = UserPicture::of_kind(kind) {
            let Some(text) = which.native(&id)? else { continue };
            text
        } else if let Some(art) = OrgPicture::of_kind(kind) {
            let Some(text) = art.native(&id)? else { continue };
            text
        } else { body };
        anyhow::ensure!(kind != "org_rules" || body.len() <= MAX_RULES_BYTES, "Rules are at most 256 KiB");
        rows.push((id, org, body));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

/// Imports one native record without routing, replica writes or implicit migration.
/// Requires idle writers; the matching metadata must be copied before pictures and organisation rules.
pub fn merge_native(kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
    anyhow::ensure!(valid_id(id), "Invalid native directory id");
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    match kind {
        "user" => {
            anyhow::ensure!(serde_json::from_str::<User>(body)?.id == id && org == personal_org(id), "Native user identity mismatch");
            write_native_json(&users_dir().join(id).join("user.json"), body)?;
        }
        team::KIND => team::merge(id, org, body)?,
        kind if kind == assistant::KIND || UserPicture::of_kind(kind).is_some() => {
            let metadata: User = serde_json::from_slice(&std::fs::read(users_dir().join(id).join("user.json"))?)?;
            anyhow::ensure!(metadata.id == id && org == personal_org(id), "Native user identity mismatch");
            match UserPicture::of_kind(kind) {
                Some(which) => which.write_native(id, body)?,
                None => assistant::write_native(id, body)?,
            }
        }
        "org" => {
            let record: Org = serde_json::from_str(body)?;
            anyhow::ensure!(record.id == id && org == id, "Native organisation identity mismatch");
            write_native_json(&org_dir(id).join("org.json"), body)?;
            team::forget(id);
            make_home(&record)?;
        }
        "org_rules" => {
            anyhow::ensure!(org == id && body.len() <= MAX_RULES_BYTES, "Invalid native organisation rules");
            let metadata: Org = serde_json::from_slice(&std::fs::read(org_dir(id).join("org.json"))?)?;
            anyhow::ensure!(metadata.id == id, "Native organisation identity mismatch");
            write_native_rules(id, body)?;
        }
        _ => {
            let art = OrgPicture::of_kind(kind).context("Not a directory record kind")?;
            let metadata: Org = serde_json::from_slice(&std::fs::read(org_dir(id).join("org.json"))?)?;
            anyhow::ensure!(metadata.id == id && org == id, "Native organisation identity mismatch");
            art.write_native(id, body)?;
        }
    }
    Ok(())
}

/// Where its instructions are: `.agents/AGENTS.md` of its work folder; Personal has none of its own
fn rules_dir(id: &str) -> PathBuf {
    org_home(id).map_or_else(|| org_dir(id), |home| home.join(".agents"))
}

fn native_rules(id: &str) -> Result<String> {
    match std::fs::read_to_string(rules_dir(id).join("AGENTS.md")) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error.into()),
    }
}

fn write_native_rules(id: &str, rules: &str) -> Result<()> {
    let dir = rules_dir(id);
    std::fs::create_dir_all(&dir)?;
    let temporary = super::part_of(&dir.join("AGENTS.md"));
    std::fs::write(&temporary, rules)?;
    std::fs::rename(temporary, dir.join("AGENTS.md"))?;
    Ok(())
}

/// Organisation instructions use the same primary as organisation metadata.
pub fn org_rules(id: &str) -> Result<String> {
    anyhow::ensure!(valid_id(id), "not an organisation id: {id}");
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let text = if records::default_files_primary()? {
        native_rules(id)?
    } else { records::get_for_org("org_rules", id, id)?.unwrap_or_default() };
    anyhow::ensure!(text.len() <= MAX_RULES_BYTES, "Rules are at most 256 KiB");
    Ok(text)
}

pub fn set_org_rules(id: &str, rules: &str) -> Result<()> {
    anyhow::ensure!(valid_id(id), "not an organisation id: {id}");
    anyhow::ensure!(rules.len() <= MAX_RULES_BYTES, "Rules are at most 256 KiB");
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    org(id)?.context("Organisation not found")?;
    records::put_native("org_rules", id, id, rules)?;
    write_native_rules(id, rules)
}

/// Organisations the user owns or is a member of
pub fn orgs_of(user: &str) -> Result<Vec<Org>> {
    let mut orgs: Vec<Org> = list_orgs()?
        .into_iter()
        .filter(|o| o.role_of(user).is_some())
        .collect();
    orgs.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(orgs)
}

/// Whose a saved thing is and who else it is for: what [`role`] is asked about
pub struct Thing<'a> {
    /// None: the organisation's own (its connections, a run across projects), for its admins
    pub owner: Option<&'a str>,
    pub org: String,
    /// `members` (those listed and the teams listed, while they are in the organisation), `org` (every member of the organisation), else the owner and admins
    pub share: Option<&'a str>,
    pub members: &'a [String],
}

/// The one access rule. The role `caller` has towards a thing: `owner` of it; else its role in the
/// thing's organisation when that is `owner` or `admin`, or when the thing is shared with it. None: it
/// may not know of it. The machine's own user also reaches a thing that nobody else would: its owner
/// cannot be found, or its organisation is gone. An organisation whose record only cannot be read keeps
/// its things closed to all but their owners. An error says that a store is away, and opens nothing.
pub fn role(thing: &Thing, caller: &str) -> Result<Option<String>> {
    if thing.owner == Some(caller) {
        return Ok(Some("owner".into()));
    }
    let local = || (caller == LOCAL_USER).then(|| "owner".to_string());
    let org = match org(&thing.org) {
        Ok(None) if caller == LOCAL_USER => return Ok(local()),
        Err(error) if super::unreadable::is(&error) => None,
        found => found?,
    };
    let role = org.as_ref().and_then(|org| org.role_of(caller).map(str::to_string));
    if matches!(role.as_deref(), Some("owner" | "admin")) {
        return Ok(role);
    }
    let shared = match thing.share {
        // Being listed counts while in the organisation. An owner's Personal has no members: there the list is all
        Some("members") if org.as_ref().is_some_and(|org| org.in_teams(thing.members, caller)) => true,
        Some("members") => thing.members.iter().any(|member| member == caller) && (role.is_some() || thing.owner.is_some_and(|owner| thing.org == personal_org(owner))),
        Some("org") => role.is_some(),
        _ => false,
    };
    if shared {
        // Listed in the owner's Personal: reads and writes as a member
        return Ok(Some(role.unwrap_or_else(|| "member".into())));
    }
    let lost = caller == LOCAL_USER && match thing.owner {
        Some(owner) => user(owner).or_else(|error| if super::unreadable::is(&error) { Ok(None) } else { Err(error) })?.is_none(),
        None => false,
    };
    Ok(if lost { local() } else { None })
}

/// Whether `user` is in the organisation `org`, in any role. One that is gone, or whose record cannot be
/// read, has nobody in it; an error says that the store is away
pub fn in_org(org: &str, user: &str) -> Result<bool> {
    match self::org(org) {
        Err(error) if super::unreadable::is(&error) => Ok(false),
        found => Ok(found?.is_some_and(|org| org.role_of(user).is_some())),
    }
}

/// Whether `caller` is the owner or an admin of the organisation `org`
pub fn manages(org: &str, caller: &str) -> Result<bool> {
    let role = role(&Thing { owner: None, org: org.into(), share: None, members: &[] }, caller)?;
    Ok(matches!(role.as_deref(), Some("owner" | "admin")))
}

/// The organisation of a session (its personal organisation when it names none). An automation and its
/// runs name none: theirs is their project's, now
pub fn org_of(header: &SessionHeader) -> String {
    if let (Some("automation" | "run"), Some(project)) = (header.kind.as_deref(), &header.project_id) {
        match crate::workspace::find_project_org(project) {
            Ok(Some(org)) => return org,
            Ok(None) => return personal_org(owner_of(header)),
            Err(error) => tracing::warn!("The organisation of project {project} cannot be read: {error}"),
        }
    }
    named_org(header)
}

/// The organisation as the header alone tells it. A store that writes a header may ask nothing else: a
/// question to the project's store waits for the queue of records, which may be waiting for this write
pub fn named_org(header: &SessionHeader) -> String {
    header.org_id.clone().unwrap_or_else(|| personal_org(owner_of(header)))
}

/// The owner of a session (the local user when it names none)
pub fn owner_of(header: &SessionHeader) -> &str {
    header.owner.as_deref().unwrap_or(LOCAL_USER)
}

/// Whether `user` may open (read) the session: its owner; a listed member, or one of a listed team, when shared with members; any
/// member of its organisation (viewers too) when shared with the organisation. A chat in a project is part
/// of that work: shared with the organisation it is for those who may open the project, and the
/// organisation's owner and admins open it always. Any other chat is closed to them too
pub fn may_open(header: &SessionHeader, user: &str) -> bool {
    access(header, user).is_some()
}

/// Whether `user` may write to the session (messages, documents, its header): as `may_open`, except a
/// viewer of the organisation, who only reads what is shared with them
pub fn may_write(header: &SessionHeader, user: &str) -> bool {
    access(header, user).is_some_and(|role| role != "viewer")
}

/// The caller's role towards a session it may open (`owner` of the session, or its role in the
/// session's organisation), None when it may not open it, or not now because of a lock ([`super::lock`])
pub(crate) fn access(header: &SessionHeader, user: &str) -> Option<String> {
    access_behind_lock(header, user).filter(|_| super::lock::of(header, user).is_none())
}

/// The same without the lock: a list shows that something is there
pub fn access_behind_lock(header: &SessionHeader, user: &str) -> Option<String> {
    let owner = owner_of(header);
    if owner == user {
        return Some("owner".into());
    }
    shared_role(header, owner, user).unwrap_or_else(|error| { tracing::warn!("Organisation access check failed: {error:#}"); None })
}

fn shared_role(header: &SessionHeader, owner: &str, user: &str) -> Result<Option<String>> {
    let (org, share) = (org_of(header), header.share.as_deref());
    let thing = Thing { owner: Some(owner), org, share, members: &header.members };
    // An automation and a run are their project's own (`org_of`), not somebody's chat
    if matches!(header.kind.as_deref(), Some("automation" | "run")) { return role(&thing, user); }
    let project = header.project_id.as_deref().map(|id| crate::workspace::role_in_project(id, &thing.org, user)).transpose()?.flatten();
    match (project, share) {
        (Some(role), Some("org")) => Ok(role),
        (Some(_), _) | (None, Some("org")) => role(&thing, user),
        // Shared with somebody it is a chat of the organisation, which its head and admins open too
        (None, Some("members")) => role(&thing, user),
        // As in the owner's Personal: nobody else, except the machine's own user when the owner is gone
        (None, _) => role(&Thing { org: personal_org(owner), share: None, ..thing }, user),
    }
}

/// Whether `user` may change who owns or sees the session: its owner or an admin of its organisation
pub fn may_manage(header: &SessionHeader, user: &str) -> bool {
    access(header, user).is_some_and(|role| matches!(role.as_str(), "owner" | "admin"))
}

/// Marks an organisation for deletion after its `delete_after_days` (default 30); its sessions stay
/// until then
pub fn mark_deleting(id: &str) -> Result<Org> {
    let marked = change_org(id, |org| {
        let days = org.settings.delete_after_days.map_or(DEFAULT_DELETE_AFTER_DAYS, i64::from);
        let after = chrono::Utc::now() + chrono::Duration::days(days);
        org.deleting_after = Some(after.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        anyhow::Ok(())
    });
    marked?.with_context(|| format!("no organisation {id}"))?
}

/// Organisations whose `deleting_after` has passed at `now`
pub fn orgs_due(now: chrono::DateTime<chrono::Utc>) -> Result<Vec<Org>> {
    let mut due: Vec<Org> = list_orgs()?
        .into_iter()
        .filter(|o| {
            o.deleting_after
                .as_deref()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .is_some_and(|t| t <= now)
        })
        .collect();
    due.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(due)
}

/// Removes an organisation's record and its work folder; a user whose active
/// organisation it was goes back to the personal one. Users are never removed with it. The caller
/// removes its sessions first.
pub fn remove_org(id: &str) -> Result<()> {
    anyhow::ensure!(valid_id(id), "not an organisation id: {id}");
    let _write = ORG_FILES.lock().unwrap_or_else(|error| error.into_inner());
    for user in list_users()? {
        // A later organisation may get the same id
        if user.active_org.as_deref() == Some(id) || user.joined.iter().any(|org| org == id) {
            update_user(&user.id, |user| {
                user.active_org.take_if(|org| org == id);
                user.joined.retain(|org| org != id);
            })?;
        }
    }
    for kind in ["org_rules"].into_iter().chain(OrgPicture::KINDS) {
        records::delete_native(kind, id)?;
    }
    for (team, _) in records::list_prefix_for_org(team::KIND, "team_", id)? { records::delete(team::KIND, &team)?; }
    team::forget(id);
    for dir in org_home(id).into_iter().chain([org_dir(id)]) {
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
    }
    super::backends::records::delete("org", id)?;
    super::lock::forget(&super::lock::Thing::Org(id.into()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(test)]
    mod successful_reads {
        use super::super::{Org, User};
        pub(super) fn user(id: &str) -> Option<User> { super::super::user(id).expect("user read") }
        pub(super) fn org(id: &str) -> Option<Org> { super::super::org(id).expect("org read") }
        pub(super) fn orgs_of(id: &str) -> Vec<Org> { super::super::orgs_of(id).expect("org list") }
        pub(super) fn working_org(id: &str) -> String { super::super::working_org(id).expect("working org") }
        pub(super) fn orgs_due(now: chrono::DateTime<chrono::Utc>) -> Vec<Org> { super::super::orgs_due(now).expect("due org list") }
    }
    use successful_reads::{user, org, orgs_of, working_org, orgs_due};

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
    fn test_user_initialization_retries_missing_personal_org() -> Result<()> {
        if !crate::memory::test_home::run("memory::directory::tests::test_user_initialization_retries_missing_personal_org")? { return Ok(()); }
        let home = std::env::temp_dir().join(format!("cluaiz-user-retry-{}", uuid::Uuid::new_v4().simple()));
        TEST_ROOT.with(|root| *root.borrow_mut() = Some(home.clone()));
        let personal = org_dir(&personal_org("u_retry"));
        std::fs::create_dir_all(personal.parent().context("org parent")?)?;
        std::fs::write(&personal, "blocks directory creation")?;
        assert!(ensure_user("u_retry").is_err());
        let first = user("u_retry").context("user was saved before org failure")?;
        assert!(org(&personal_org("u_retry")).is_none());
        std::fs::remove_file(&personal)?;
        let retried = ensure_user("u_retry")?;
        assert_eq!(retried.created, first.created);
        assert!(org(&personal_org("u_retry")).is_some());
        crate::memory::test_home::remove_folder(home)?;
        TEST_ROOT.with(|root| *root.borrow_mut() = None);
        Ok(())
    }

    #[test]
    fn test_who_may_open_a_session() -> Result<()> {
        if !crate::memory::test_home::run("memory::directory::tests::test_who_may_open_a_session")? { return Ok(()); }
        let home = std::env::temp_dir().join(format!("cluaiz-directory-test-{}", uuid::Uuid::new_v4().simple()));
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(home.clone()));
        ensure_user("u_ravi").unwrap();
        ensure_user("u_sita").unwrap();
        ensure_user("u_john").unwrap();
        save_org(&Org {
            id: "org_acme".into(),
            name: "Acme".into(),
            owner: "u_ravi".into(),
            members: vec![Member::new("u_sita", "member"), Member::new("u_vee", "viewer")],
            created: now(),
            settings: OrgSettings { delete_after_days: Some(7), ..Default::default() },
            ..Default::default()
        })
        .unwrap();

        // Owner only (default): nobody else opens it, the head of the org neither
        let private = header(Some("u_sita"), Some("org_acme"), None, &[]);
        assert!(may_open(&private, "u_sita"));
        for other in ["u_ravi", "u_john", LOCAL_USER] {
            assert!(!may_open(&private, other) && !may_manage(&private, other), "{other}");
        }
        let with_john = header(Some("u_sita"), Some("org_acme"), Some("members"), &["u_john"]);
        assert!(may_open(&with_john, "u_ravi") && !may_open(&with_john, "u_vee"), "what is shared with somebody is a chat of the organisation: its head opens it, others do not");
        // Shared with listed members
        let members = header(Some("u_ravi"), Some("org_acme"), Some("members"), &["u_john", "u_sita", "u_vee"]);
        assert!(may_write(&members, "u_sita") && may_open(&members, "u_vee") && !may_write(&members, "u_vee"), "with their role in it");
        assert!(!may_open(&members, "u_john"), "listed, and not in the organisation");
        let personal = header(Some("u_ravi"), None, Some("members"), &["u_john"]);
        assert!(may_open(&personal, "u_john") && !may_open(&personal, "u_sita"));
        assert!(!may_open(&header(Some("u_ravi"), Some("org_acme"), Some("members"), &[]), "u_sita"));
        // Shared with the org: members yes, outsiders no
        let org_wide = header(Some("u_ravi"), Some("org_acme"), Some("org"), &[]);
        assert!(may_open(&org_wide, "u_sita"));
        assert!(!may_open(&org_wide, "u_john"));
        // Roles: the owner and an admin manage; a viewer reads what is shared but never writes
        let acme = org("org_acme").unwrap();
        assert_eq!((acme.role_of("u_ravi"), acme.role_of("u_vee"), acme.role_of("u_john")), (Some("owner"), Some("viewer"), None));
        assert!(acme.is_admin("u_ravi") && !acme.is_admin("u_sita"));
        assert!(may_open(&org_wide, "u_vee") && !may_write(&org_wide, "u_vee"));
        assert!(may_write(&org_wide, "u_sita") && may_manage(&org_wide, "u_ravi"));
        assert!(may_write(&personal, "u_john"), "listed in the owner's Personal");
        assert!(!may_open(&private, "u_vee") && !may_manage(&org_wide, "u_vee"));
        // A session that names no owner is the local user's, in their personal org
        let old = header(None, None, None, &[]);
        assert!(may_open(&old, LOCAL_USER));
        assert!(!may_open(&old, "u_sita"));
        assert_eq!(org_of(&old), "org_u_owner");
        // Whose owner or organisation is gone: only the machine's own user still reaches it
        for lost in [header(Some("u_nobody"), Some("org_acme"), None, &[]), header(Some("u_sita"), Some("org_gone"), Some("org"), &[])] {
            assert!(may_manage(&lost, LOCAL_USER));
            assert!(!may_open(&lost, "u_john") && !may_open(&lost, "u_vee"));
        }
        assert!(!may_open(&private, LOCAL_USER), "not somebody else's, only because it is on this machine");
        assert!(manages("org_acme", "u_ravi").unwrap() && !manages("org_acme", "u_sita").unwrap() && !manages("org_acme", LOCAL_USER).unwrap());
        let unknown = |user: &str| crate::workspace::project_role(user, "no-such-project").unwrap();
        assert_eq!((unknown(LOCAL_USER).as_deref(), unknown("u_sita"), unknown("u_ravi")), (Some("owner"), None, None));
        // Personal orgs were made; orgs_of lists membership
        assert!(org("org_u_sita").is_some());
        assert_eq!(orgs_of("u_sita").iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["org_acme", "org_u_sita"]);
        // Deleting marks, nothing is removed
        let marked = mark_deleting("org_acme").unwrap();
        assert!(marked.deleting_after.is_some() && org("org_acme").is_some());
        // The organisation's own number of days is used, not a fixed one
        let after = chrono::DateTime::parse_from_rfc3339(marked.deleting_after.as_deref().unwrap()).unwrap();
        let days = (after.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_hours();
        assert!((7 * 24 - 1..=7 * 24).contains(&days), "{days}");
        // Profile switch: the active org while still a member, else the personal one
        let mut sita = user("u_sita").unwrap();
        sita.active_org = Some("org_acme".into());
        save_user(&sita).unwrap();
        assert_eq!(working_org("u_sita"), "org_u_sita", "an org being deleted is not a working org");
        sita.active_org = Some("org_nowhere".into());
        save_user(&sita).unwrap();
        assert_eq!(working_org("u_sita"), "org_u_sita");
        // Due only once its own date has passed; removal keeps the users
        sita.active_org = Some("org_acme".into());
        save_user(&sita).unwrap();
        assert!(orgs_due(chrono::Utc::now()).is_empty());
        let later = chrono::Utc::now() + chrono::Duration::days(8);
        assert_eq!(orgs_due(later).iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["org_acme"]);
        remove_org("org_acme").unwrap();
        assert!(org("org_acme").is_none() && orgs_due(later).is_empty());
        assert!(user("u_sita").is_some_and(|u| u.active_org.is_none()) && user("u_ravi").is_some());
        let _ = std::fs::remove_dir_all(home);
            Ok(())
    }
}

#[cfg(test)]
#[path = "test_directory_primary.rs"]
mod primary_tests;

#[cfg(test)]
#[path = "test_org_rules_primary.rs"]
mod rules_primary_tests;

#[cfg(test)]
#[path = "test_directory_joined.rs"]
mod joined_tests;

#[cfg(test)]
#[path = "test_directory_picture.rs"]
mod picture_tests;

#[cfg(test)]
#[path = "test_directory_org.rs"]
mod organisation_tests;

#[cfg(test)]
#[path = "test_directory_copy.rs"]
mod copy_tests;
