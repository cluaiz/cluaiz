//! The teams of an organisation, its logo and banner, leaving it, and taking back its deletion.
//!
//! A chat is shared with a team by the team's id in its `members` (`sessions.set_header`). A project is given to a
//! team here, in the team's own file. Who opens it then is decided in one place, `directory::role`.

use super::orgs::{admin_org, blocking, changed, changed_by_member, failed, member_org, org_json};
use super::sessions::user_of;
use crate::cep::CallCtx;
use cluaiz_agents::memory::directory::{self, Org, OrgPicture, Team};
use cluaiz_agents::workspace::{memory, projects::Projects, Workspace};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OrgId {
    /// The organisation
    org_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewTeam {
    /// The organisation
    org_id: String,
    /// Shown name, 1 to 100 characters in one line; no other team of the organisation has it
    name: String,
    /// What the team is for, at most 2000 characters
    #[serde(default)]
    task: String,
    /// The user who leads it; is put into the team too
    #[serde(default)]
    lead: Option<String>,
    /// The users in it, all of them users of the organisation
    #[serde(default)]
    users: Vec<String>,
    /// The projects it works on, all of them of the organisation: each opens to every user of the team
    #[serde(default)]
    projects: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChangeTeam {
    /// The organisation
    org_id: String,
    /// The team
    team_id: String,
    /// New name; leave out to keep it
    #[serde(default)]
    name: Option<String>,
    /// What the team is for, at most 2000 characters; empty removes it
    #[serde(default)]
    task: Option<String>,
    /// The user who leads it, who is put into the team too; null: nobody; leave out to keep it
    #[serde(default, deserialize_with = "super::profile::sent")]
    #[schemars(with = "Option<String>")]
    lead: Option<Option<String>>,
    /// Users to put into the team; who is in it already stays
    #[serde(default)]
    add: Vec<String>,
    /// Users to take out of the team; who is not in it is passed over. A lead who goes leads it no more
    #[serde(default)]
    remove: Vec<String>,
    /// Projects to give to the team; one it has already stays
    #[serde(default)]
    add_projects: Vec<String>,
    /// Projects to take from the team; one it does not have is passed over
    #[serde(default)]
    remove_projects: Vec<String>,
}

/// Where the notes of a team that is deleted go
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Notes {
    /// To the notes of the organisation, which everybody in it reads
    Organisation,
    /// They are deleted with the team
    #[default]
    Delete,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteTeam {
    /// The organisation
    org_id: String,
    /// The team
    team_id: String,
    /// What becomes of the team's notes: `organisation` gives them to everybody in it, `delete` (default) deletes them
    #[serde(default)]
    notes: Notes,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Which {
    Logo,
    Banner,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Picture {
    /// The organisation
    org_id: String,
    /// `logo` or `banner`
    which: Which,
}

fn bad(message: impl Into<String>) -> CepError {
    CepError::invalid_params(message.into(), Vec::new(), None)
}

/// A name for the team `of` (None: a new one) that no other team of the organisation has
fn free_name(org: &Org, name: String, of: Option<&str>) -> Result<String, CepError> {
    let name = super::invites::name_of(Some(name))?;
    if name.is_empty() {
        return Err(bad("A team has a name of 1 to 100 characters"));
    }
    if org.teams.iter().any(|team| Some(team.id.as_str()) != of && team.name.to_lowercase() == name.to_lowercase()) {
        return Err(CepError::conflict("team_exists", format!("The organisation has a team '{name}'")));
    }
    Ok(name)
}

/// Puts users of the organisation into the team, each once
fn put_in(org: &Org, team: &mut Team, users: Vec<String>) -> Result<(), CepError> {
    for user in users {
        if org.role_of(&user).is_none() {
            return Err(bad(format!("'{user}' is not in the organisation: nothing was changed")));
        }
        if !team.users.contains(&user) {
            team.users.push(user);
        }
    }
    Ok(())
}

/// Names the lead, who is in the team then
fn set_lead(org: &Org, team: &mut Team, lead: Option<String>) -> Result<(), CepError> {
    put_in(org, team, lead.iter().cloned().collect())?;
    team.lead = lead;
    Ok(())
}

fn checked_task(task: String) -> Result<String, CepError> {
    let task = task.trim().to_string();
    if task.chars().count() > super::orgs::MAX_ABOUT { return Err(bad(format!("`task` is at most {} characters", super::orgs::MAX_ABOUT))); }
    Ok(task)
}

/// Refuses a project that is not one of the organisation. True: all of them are the caller's own
fn check_projects(caller: &str, org: &str, projects: &[String]) -> Result<bool, CepError> {
    let mut own = true;
    for id in projects {
        let found = Projects::shared().get(id).map_err(failed)?.filter(|found| found.project.org() == org);
        let Some(found) = found.filter(|found| found.project.role(caller).is_ok_and(|role| role.is_some())) else {
            return Err(bad(format!("'{id}' is no project of the organisation that you can open: nothing was changed")));
        };
        own &= found.project.owner() == caller;
    }
    Ok(own)
}

fn give(team: &mut Team, projects: Vec<String>) {
    for project in projects {
        if !team.projects.contains(&project) { team.projects.push(project); }
    }
}

fn place_of(org: &Org, team: &str) -> Result<usize, CepError> {
    org.teams.iter().position(|one| one.id == team).ok_or_else(|| CepError::not_found("team_not_found", format!("No team '{team}' in this organisation")))
}

fn team_json(org: &Org, team: &str) -> Value {
    let mut value = org_json(org);
    value["team_id"] = json!(team);
    value
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let team = json!({ "id": "team_5b0c1e7d92af4836", "name": "Design", "task": "Our website and its pictures", "lead": "u_sita", "users": ["u_sita"], "projects": ["prj_9d41f0a7c3be2586"], "created": "2027-01-02T10:00:00.000Z" });
    let org = json!({ "id": "org_acme", "name": "Acme", "owner": "u_owner", "owner_name": "Owner", "owner_picture": null, "members": [{ "user": "u_sita", "role": "member", "name": "Sita", "picture": null }], "teams": [team], "created": "2026-12-03T10:00:00.000Z", "settings": {}, "personal": false });
    let (mut made, mut without) = (org.clone(), org.clone());
    made["team_id"] = team["id"].clone();
    if let Some(fields) = without.as_object_mut() {
        fields.remove("teams");
    }
    let no_org = "No such organisation, or the caller is not a member";
    let no_admin = "The caller is not an admin of the organisation";
    registry
        .add(
            "orgs.create_team",
            Meta::new(Scope::Write, "Makes a team in an organisation (admins). Its projects are open to everybody in it, and so is a chat with the team's id in its `members`")
                .error(-32004, "org_not_found", no_org)
                .error(-32002, "forbidden", no_admin)
                .error(-32005, "team_exists", "The organisation has a team with this name; upper and lower case are the same")
                .error(-32602, "invalid_params", "The name is empty or too long, a user or project is not of the organisation, or it is a personal one; nothing was changed")
                .example(json!({ "org_id": "org_acme", "name": "Design", "task": "Our website and its pictures", "lead": "u_sita", "projects": ["prj_9d41f0a7c3be2586"] }), made.clone()),
            |_: CallCtx, call: Call, p: NewTeam| async move {
                let user = user_of(&call);
                blocking(move || {
                    member_org(&user, &p.org_id)?;
                    let task = checked_task(p.task)?;
                    check_projects(&user, &p.org_id, &p.projects)?;
                    let mut id = String::new();
                    let org = changed(&user, &p.org_id, |org| {
                        if org.id == directory::personal_org(&org.owner) {
                            return Err(bad("A personal organisation has no teams"));
                        }
                        let mut team = Team::new(free_name(org, p.name, None)?);
                        put_in(org, &mut team, p.users)?;
                        set_lead(org, &mut team, p.lead)?;
                        team.task = task;
                        give(&mut team, p.projects);
                        id.clone_from(&team.id);
                        org.teams.push(team);
                        Ok(())
                    })?;
                    Ok(team_json(&org, &id))
                })
                .await
            },
        )
        .add(
            "orgs.update_team",
            Meta::new(Scope::Write, "Changes a team's name, task, lead, users or projects (admins; the owner of a project gives it to a team or takes it back themselves). Who comes in opens at once what the team has, who goes out loses it")
                .error(-32004, "org_not_found", no_org)
                .error(-32004, "team_not_found", "The organisation has no such team")
                .error(-32002, "forbidden", no_admin)
                .error(-32005, "team_exists", "Another team of the organisation has this name")
                .error(-32602, "invalid_params", "The name is empty or too long, or a user or project is not of the organisation; nothing was changed")
                .example(json!({ "org_id": "org_acme", "team_id": team["id"], "add": ["u_sita"] }), made),
            |_: CallCtx, call: Call, p: ChangeTeam| async move {
                let user = user_of(&call);
                blocking(move || {
                    let admin = member_org(&user, &p.org_id)?.is_admin(&user);
                    let task = p.task.map(checked_task).transpose()?;
                    let own = check_projects(&user, &p.org_id, &p.add_projects)?;
                    if !admin {
                        // Not an admin: only their own projects, and nothing else of the team
                        let rest = p.name.is_none() && task.is_none() && p.lead.is_none() && p.add.is_empty() && p.remove.is_empty();
                        let named = !(p.add_projects.is_empty() && p.remove_projects.is_empty());
                        if !(rest && named && own && check_projects(&user, &p.org_id, &p.remove_projects)?) {
                            return Err(CepError::forbidden("org_admin"));
                        }
                    }
                    let change = |org: &mut Org| {
                        let at = place_of(org, &p.team_id)?;
                        let mut team = org.teams[at].clone();
                        if let Some(name) = p.name {
                            team.name = free_name(org, name, Some(&p.team_id))?;
                        }
                        if let Some(task) = task { team.task = task; }
                        p.remove.iter().for_each(|user| team.drop_user(user));
                        put_in(org, &mut team, p.add)?;
                        if let Some(lead) = p.lead { set_lead(org, &mut team, lead)?; }
                        team.projects.retain(|project| !p.remove_projects.contains(project));
                        give(&mut team, p.add_projects);
                        org.teams[at] = team;
                        Ok(())
                    };
                    let org = if admin { changed(&user, &p.org_id, change)? } else { changed_by_member(&user, &p.org_id, change)? };
                    Ok(team_json(&org, &p.team_id))
                })
                .await
            },
        )
        .add(
            "orgs.delete_team",
            Meta::new(Scope::Write, "Deletes a team (admins). Its users, projects and chats stay in the organisation; its own rules, skills and notes go with it. What was open through the team is closed to its users, unless it is open to them in another way")
                .error(-32004, "org_not_found", no_org)
                .error(-32004, "team_not_found", "The organisation has no such team")
                .error(-32002, "forbidden", no_admin)
                .error(-32010, "notes_not_moved", "The notes could not be given to the organisation; nothing was deleted")
                .example(json!({ "org_id": "org_acme", "team_id": team["id"], "notes": "organisation" }), without.clone()),
            |_: CallCtx, call: Call, p: DeleteTeam| async move {
                let user = user_of(&call);
                blocking(move || {
                    if p.notes == Notes::Organisation {
                        // First of all the same questions as below: nobody else copies a note
                        let org = admin_org(&user, &p.org_id)?;
                        place_of(&org, &p.team_id)?;
                        if let (Some(from), Some(to)) = (directory::team_home(&org.id, &p.team_id), directory::org_home(&org.id)) {
                            let read = |folder| Workspace::for_folder_as(folder, &[], &user);
                            memory::hand_over(&read(&from), &read(&to)).map_err(|error| CepError::unavailable("notes_not_moved", error))?;
                        }
                    }
                    let org = changed(&user, &p.org_id, |org| {
                        let at = place_of(org, &p.team_id)?;
                        org.teams.remove(at);
                        Ok(())
                    })?;
                    Ok(org_json(&org))
                })
                .await
            },
        )
        .add(
            "orgs.leave",
            Meta::new(Scope::Write, "The caller leaves an organisation and its teams. Their own chats and projects stay theirs; what others shared there is closed to them")
                .error(-32004, "org_not_found", no_org)
                .error(-32005, "org_owner", "The owner does not leave their organisation; they delete it with `orgs.delete`")
                .example(json!({ "org_id": "org_acme" }), json!({ "left": "org_acme", "working_org": "org_u_sita" })),
            |_: CallCtx, call: Call, p: OrgId| async move {
                let user = user_of(&call);
                blocking(move || {
                    member_org(&user, &p.org_id)?;
                    let left = directory::change_org(&p.org_id, |org| {
                        if org.owner == user {
                            return Err(CepError::conflict("org_owner", "You own this organisation: delete it instead of leaving it"));
                        }
                        org.drop_member(&user);
                        Ok(())
                    });
                    left.map_err(failed)?.ok_or_else(|| super::orgs::not_found(&p.org_id))??;
                    if let Some(org) = directory::org(&p.org_id).map_err(failed)? { super::orgs::left(&org, &user); }
                    directory::forget_org(&user, &p.org_id).map_err(failed)?;
                    Ok(json!({ "left": p.org_id, "working_org": directory::working_org(&user).map_err(failed)? }))
                })
                .await
            },
        )
        .add(
            "orgs.restore",
            Meta::new(Scope::Write, "Takes back `orgs.delete` before its date (admins): the organisation is used again as before. Invitations that were open at the deletion stay ended")
                .error(-32004, "org_not_found", "No such organisation (also one that is removed already), or the caller is not a member")
                .error(-32002, "forbidden", no_admin)
                .example(json!({ "org_id": "org_acme" }), without),
            |_: CallCtx, call: Call, p: OrgId| async move {
                let user = user_of(&call);
                blocking(move || Ok(org_json(&changed(&user, &p.org_id, |org| { org.deleting_after = None; Ok(()) })?))).await
            },
        )
        .add(
            "orgs.picture",
            Meta::new(Scope::Read, "The logo or the banner of an organisation the caller belongs to; `orgs.update` sets them")
                .no_mcp()
                .error(-32004, "org_not_found", no_org)
                .example(json!({ "org_id": "org_acme", "which": "logo" }), json!({ "org_id": "org_acme", "which": "logo", "version": "9f2b61c07de4a853", "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…" })),
            |_: CallCtx, call: Call, p: Picture| async move {
                let user = user_of(&call);
                blocking(move || {
                    let org = member_org(&user, &p.org_id)?;
                    let (which, name) = match p.which { Which::Logo => (OrgPicture::Logo, "logo"), Which::Banner => (OrgPicture::Banner, "banner") };
                    let (version, picture) = which.read(&org.id).map_err(failed)?.unzip();
                    Ok(json!({ "org_id": org.id, "which": name, "version": version, "picture": picture }))
                })
                .await
            },
        );
}

/// Sets what was sent of an organisation's pictures, after every one of them was checked
pub(super) fn set_pictures(user: &str, id: &str, pictures: [(OrgPicture, Option<Option<String>>); 2]) -> Result<Org, CepError> {
    let mut org = admin_org(user, id)?;
    for (which, sent) in pictures {
        if let Some(picture) = sent {
            org = which.set(id, picture.as_deref()).map_err(failed)?;
        }
    }
    Ok(org)
}
