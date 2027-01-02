//! The folders of an organisation that hold agent files without being a project: the organisation's own, one for
//! each team and one for each user in it (`directory_home.rs` has the tree). Each has an id like a project, so that
//! a chat, an automation or a note names it the same way: `org_…`, `team_…`, and `org_….u_…` for a user's own.
//! They are made from the organisation's record and have none of their own, so they are in no list of projects and
//! cannot be renamed, moved or unlinked as one.
//!
//! What a chat of an organisation reads besides its folder is decided here ([`layers`]): the organisation's files,
//! those of the teams the chat or its project is for, and the user's own in this organisation. Nothing of Personal.

use super::projects::{Found, Project};
use crate::memory::directory::{self, Org, Team};
use anyhow::Result;
use std::path::{Component, Path, PathBuf};

/// `Project::kind` of these
pub const KIND: &str = "home";

enum Home {
    Org(Org),
    Team(Org, Team),
    User(Org, String),
}

/// The id of a user's own folder in an organisation
pub fn user_id(org: &str, user: &str) -> String {
    format!("{org}.{user}")
}

fn find(id: &str) -> Result<Option<Home>> {
    if directory::is_team(id) {
        return Ok(directory::org_of_team(id)?.and_then(|org| org.teams.iter().find(|team| team.id == id).cloned().map(|team| Home::Team(org, team))));
    }
    if !id.starts_with("org_") || directory::is_personal_org(id) { return Ok(None); }
    let (org, user) = id.split_once('.').map_or((id, None), |(org, user)| (org, Some(user)));
    let Some(org) = directory::org(org)? else { return Ok(None) };
    Ok(match user {
        None => Some(Home::Org(org)),
        Some(user) => org.role_of(user).is_some().then(|| Home::User(org, user.to_string())),
    })
}

/// The folder with this id, in the form of a project
pub(super) fn get(id: &str) -> Result<Option<Found>> {
    let Some(home) = find(id)? else { return Ok(None) };
    let (org, owner, name, folder) = match &home {
        Home::Org(org) => (org, &org.owner, org.name.clone(), directory::org_home(&org.id)),
        Home::Team(org, team) => (org, team.lead.as_ref().unwrap_or(&org.owner), team.name.clone(), directory::team_home(&org.id, &team.id)),
        Home::User(org, user) => (org, user, directory::user(user)?.map(|user| user.name).unwrap_or_default(), directory::user_home(&org.id, user)),
    };
    let Some(folder) = folder else { return Ok(None) };
    let project = Project {
        id: id.into(), name, kind: KIND.into(), path: None, created: org.created.clone(), updated: org.created.clone(),
        owner: Some(owner.clone()), org_id: Some(org.id.clone()), share: None, members: Vec::new(), opened: None, revision: 0, app: None, later: Default::default(),
    };
    Ok(Some(Found { project, work_dir: folder.clone(), folder }))
}

/// The role of `user` in it. The organisation's files are read by everybody in it and changed by its admins; a
/// team's are its users' (a viewer of the organisation only reads); what is a user's own is nobody else's
pub(super) fn role(id: &str, user: &str) -> Result<Option<String>> {
    let Some(home) = find(id)? else { return Ok(None) };
    let (Home::Org(org) | Home::Team(org, _) | Home::User(org, _)) = &home;
    if crate::memory::lock::of_org(&org.id, user).is_some() { return Ok(None); }
    let role = match &home {
        Home::User(_, own) => (own == user).then_some("owner"),
        Home::Org(org) => org.role_of(user).map(|_| if org.is_admin(user) { "admin" } else { "viewer" }),
        Home::Team(org, _) if org.is_admin(user) => Some("admin"),
        Home::Team(org, team) => org.role_of(user).filter(|_| team.users.iter().any(|one| one == user)).map(|role| match role {
            "viewer" => "viewer",
            _ if team.lead.as_deref() == Some(user) => "admin",
            _ => "member",
        }),
    };
    Ok(role.map(str::to_string))
}

/// Those `user` has a role in, with the role: of every organisation the organisation itself, then the teams, then
/// the user's own
pub fn of_user(user: &str) -> Result<Vec<(Found, String)>> {
    let mut found = Vec::new();
    for org in directory::orgs_of(user)?.into_iter().filter(|org| !directory::is_personal_org(&org.id)) {
        let teams = org.teams.iter().map(|team| team.id.clone());
        for id in std::iter::once(org.id.clone()).chain(teams).chain([user_id(&org.id, user)]) {
            if let (Some(home), Some(role)) = (get(&id)?, role(&id, user)?) { found.push((home, role)); }
        }
    }
    Ok(found)
}

/// Every one of them that is here, for what runs by itself
pub fn all() -> Result<Vec<String>> {
    Ok(directory::work_orgs()?.into_iter().flat_map(|org| {
        let users: Vec<String> = std::iter::once(&org.owner).chain(org.members.iter().map(|member| &member.user)).map(|user| user_id(&org.id, user)).collect();
        let teams: Vec<String> = org.teams.iter().map(|team| team.id.clone()).collect();
        std::iter::once(org.id).chain(teams).chain(users)
    }).collect())
}

/// The parts of a path inside `organisations/`, and the folder they start from
fn inside(path: &Path) -> Option<(PathBuf, Vec<String>)> {
    let root = directory::homes_root();
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let at = [root.clone(), root.canonicalize().unwrap_or_else(|_| root.clone())].into_iter().find(|root| full.starts_with(root))?;
    let parts = full.strip_prefix(&at).ok()?.components().filter_map(|part| match part { Component::Normal(name) => Some(name.to_string_lossy().into_owned()), _ => None }).collect();
    Some((at, parts))
}

/// The id of the home whose folder is exactly `path`
pub fn id_of(path: &Path) -> Option<String> {
    let parts = inside(path)?.1;
    match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [org] => Some(org.into()),
        [_, "teams", team] => Some(team.into()),
        [org, "users", user] => Some(user_id(org, user)),
        _ => None,
    }
}

/// The home or project folder of an organisation that holds `path`: nothing above it belongs to work in it
pub fn base_of(path: &Path) -> Option<PathBuf> {
    let (mut at, parts) = inside(path)?;
    let deep = match parts.get(1).map(String::as_str) { Some("teams" | "users" | "projects") if parts.len() > 2 => 3, _ => 1 };
    parts.iter().take(deep).for_each(|part| at.push(part));
    (!parts.is_empty()).then_some(at)
}

/// A folder of an organisation whose `.agents/` a chat reads besides its own
#[derive(Debug, Clone)]
pub struct Layer {
    pub folder: PathBuf,
    /// As the user sees it where an item was found
    pub label: String,
    /// The user's own: what a team agreed on is read after it, nearer to the work
    pub own: bool,
}

/// The label of what is the user's own
pub(super) const OWN: &str = "yours in the organisation";

/// What `user` gets in a chat of the organisation `org`, nearest first: the user's own, the teams, the
/// organisation. `teams`: those the chat is for; those of its project are added. None: the user is not in it
pub fn layers(org: &str, project: Option<&str>, teams: &[String], user: &str) -> Result<Option<(String, Vec<Layer>)>> {
    if directory::is_personal_org(org) { return Ok(None); }
    let Some(org) = directory::org(org)?.filter(|org| org.role_of(user).is_some()) else { return Ok(None) };
    let mut layers = Vec::new();
    let mut add = |folder: Option<PathBuf>, label: String, own: bool| if let Some(folder) = folder { layers.push(Layer { folder, label, own }); };
    add(directory::user_home(&org.id, user), OWN.into(), true);
    for team in &org.teams {
        let for_this = teams.contains(&team.id) || project.is_some_and(|id| team.projects.iter().any(|one| one == id) || team.id == id);
        if for_this && (team.users.iter().any(|one| one == user) || org.is_admin(user)) { add(directory::team_home(&org.id, &team.id), format!("team {}", team.name), false); }
    }
    add(directory::org_home(&org.id), format!("organisation {}", org.name), false);
    Ok(Some((org.id, layers)))
}

/// Where a chat of an organisation works that names no project: the folder of its team, else the user's own.
/// None: the chat is of Personal, or `user` is not in the organisation
pub fn for_chat(org: &str, members: &[String], user: &str) -> Result<Option<String>> {
    if directory::is_personal_org(org) { return Ok(None); }
    let Some(org) = directory::org(org)?.filter(|org| org.role_of(user).is_some()) else { return Ok(None) };
    let team = org.teams.iter().find(|team| members.contains(&team.id) && team.users.iter().any(|one| one == user));
    Ok(Some(team.map_or_else(|| user_id(&org.id, user), |team| team.id.clone())))
}
