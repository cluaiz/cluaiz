//! The teams of an organisation, its logo and banner, leaving it, and taking back its deletion.
//!
//! A chat or project is shared with a team by the team's id in its `members` (`sessions.set_header`,
//! `projects.update`); who opens it then is decided in one place, `directory::role`.

use super::orgs::{admin_org, blocking, changed, failed, member_org, org_json};
use super::sessions::user_of;
use crate::cep::CallCtx;
use cluaiz_agents::memory::directory::{self, Org, OrgPicture, Team};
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
    /// The users in it, all of them people of the organisation
    #[serde(default)]
    members: Vec<String>,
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
    /// Users to put into the team; who is in it already stays
    #[serde(default)]
    add: Vec<String>,
    /// Users to take out of the team; who is not in it is passed over
    #[serde(default)]
    remove: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TeamId {
    /// The organisation
    org_id: String,
    /// The team
    team_id: String,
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

/// Puts people of the organisation into the team, each once
fn put_in(org: &Org, team: &mut Team, users: Vec<String>) -> Result<(), CepError> {
    for user in users {
        if org.role_of(&user).is_none() {
            return Err(bad(format!("'{user}' is not in the organisation: nothing was changed")));
        }
        if !team.members.contains(&user) {
            team.members.push(user);
        }
    }
    Ok(())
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
    let team = json!({ "id": "team_5b0c1e7d92af4836", "name": "Design", "members": ["u_sita"], "created": "2027-01-02T10:00:00.000Z" });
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
            Meta::new(Scope::Write, "Makes a team in an organisation (admins). Its id in the `members` of a chat or project opens that to everybody in the team")
                .error(-32004, "org_not_found", no_org)
                .error(-32002, "forbidden", no_admin)
                .error(-32005, "team_exists", "The organisation has a team with this name; upper and lower case are the same")
                .error(-32602, "invalid_params", "The name is empty or too long, somebody in `members` is not in the organisation, or it is a personal one; nothing was changed")
                .example(json!({ "org_id": "org_acme", "name": "Design", "members": ["u_sita"] }), made.clone()),
            |_: CallCtx, call: Call, p: NewTeam| async move {
                let user = user_of(&call);
                blocking(move || {
                    let mut id = String::new();
                    let org = changed(&user, &p.org_id, |org| {
                        if org.id == directory::personal_org(&org.owner) {
                            return Err(bad("A personal organisation has no teams"));
                        }
                        let mut team = Team::new(free_name(org, p.name, None)?);
                        put_in(org, &mut team, p.members)?;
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
            Meta::new(Scope::Write, "Changes a team's name or its people (admins). Who comes in opens at once what is shared with the team, who goes out loses it")
                .error(-32004, "org_not_found", no_org)
                .error(-32004, "team_not_found", "The organisation has no such team")
                .error(-32002, "forbidden", no_admin)
                .error(-32005, "team_exists", "Another team of the organisation has this name")
                .error(-32602, "invalid_params", "The name is empty or too long, or somebody in `add` is not in the organisation; nothing was changed")
                .example(json!({ "org_id": "org_acme", "team_id": team["id"], "add": ["u_sita"] }), made),
            |_: CallCtx, call: Call, p: ChangeTeam| async move {
                let user = user_of(&call);
                blocking(move || {
                    let org = changed(&user, &p.org_id, |org| {
                        let at = place_of(org, &p.team_id)?;
                        let mut team = org.teams[at].clone();
                        if let Some(name) = p.name {
                            team.name = free_name(org, name, Some(&p.team_id))?;
                        }
                        team.members.retain(|member| !p.remove.contains(member));
                        put_in(org, &mut team, p.add)?;
                        org.teams[at] = team;
                        Ok(())
                    })?;
                    Ok(team_json(&org, &p.team_id))
                })
                .await
            },
        )
        .add(
            "orgs.delete_team",
            Meta::new(Scope::Write, "Deletes a team (admins). Its people stay in the organisation; what was shared with the team is closed to them, unless it is open to them in another way")
                .error(-32004, "org_not_found", no_org)
                .error(-32004, "team_not_found", "The organisation has no such team")
                .error(-32002, "forbidden", no_admin)
                .example(json!({ "org_id": "org_acme", "team_id": team["id"] }), without.clone()),
            |_: CallCtx, call: Call, p: TeamId| async move {
                let user = user_of(&call);
                blocking(move || {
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
