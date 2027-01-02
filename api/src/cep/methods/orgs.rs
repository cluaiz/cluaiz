//! `users.*` and `orgs.*`: who the caller is, the organisations they belong to, members and roles,
//! and an organisation's rules (`AGENTS.md`). Sessions name their organisation and owner in their
//! header (`sessions.set_header`); nothing here moves or deletes a session.

use super::sessions::user_of;
use crate::cep::CallCtx;
use cluaiz_agents::memory::directory::{self, Member, Org, OrgPicture, OrgSettings, User, MAX_RULES_BYTES as MAX_RULES};
use cluaiz_agents::memory::lock;
use cluaiz_cep::{error::FORBIDDEN, Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Longest `about` of an organisation, in characters
pub(super) const MAX_ABOUT: usize = 2000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OrgId {
    /// The organisation
    org_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    /// Shown name
    name: String,
    /// Id (`org_` and letters, digits, `_`, `-`). Leave it out: then it is random and says nothing of the name
    #[serde(default)]
    org_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Set {
    /// The organisation
    org_id: String,
    /// New name
    #[serde(default)]
    name: Option<String>,
    /// What the organisation does, in its own words, at most 2000 characters; empty removes it
    #[serde(default)]
    about: Option<String>,
    /// The logo: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it
    #[serde(default, deserialize_with = "super::profile::sent")]
    #[schemars(with = "Option<String>")]
    logo: Option<Option<String>>,
    /// The banner, as `logo`
    #[serde(default, deserialize_with = "super::profile::sent")]
    #[schemars(with = "Option<String>")]
    banner: Option<Option<String>>,
    /// A word the App draws the banner from while it has no picture; the Engine only keeps it. Empty removes it
    #[serde(default)]
    banner_pattern: Option<String>,
    /// The organisation's rules (`AGENTS.md`), replaced whole; sent before every session's own rules
    #[serde(default)]
    rules: Option<String>,
    /// The organisation's own choices, replaced whole: `delete_after_days` (default 30),
    /// `default_share` for new sessions (`owner`, `members` or `org`), `voice` for its calls:
    /// `think_mode` (`off`, `on` or `auto`) and `reasoning_effort` as for chats, else as in `config.get`
    #[serde(default)]
    #[schemars(with = "Option<Value>")]
    settings: Option<OrgSettings>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Switch {
    /// The organisation to work in; null: the personal organisation
    org_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MemberParams {
    /// The organisation
    org_id: String,
    /// The user
    user_id: String,
    /// `admin`, `member` or `viewer` (default member)
    #[serde(default)]
    role: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Remove {
    /// The organisation
    org_id: String,
    /// The user
    user_id: String,
    /// Also ends every API key of the user, for the whole Engine: their other organisations and their Personal
    /// too. Only the Engine's owner may send true. Default false: the keys stay
    #[serde(default)]
    end_keys: bool,
    /// No effect here
    #[serde(default, rename = "role")]
    _role: Option<String>,
}

pub(super) fn failed(e: impl std::fmt::Display) -> CepError {
    tracing::warn!("⚠️ [Orgs] {}", e);
    CepError::internal("organisation store")
}

pub(super) fn not_found(id: &str) -> CepError {
    CepError::not_found("org_not_found", format!("No organisation '{id}'"))
}

/// The organisation if the caller belongs to it (else "not found", its existence is not told)
pub(super) fn member_org(user: &str, id: &str) -> Result<Org, CepError> {
    let org = directory::org(id).map_err(failed)?.filter(|o| o.role_of(user).is_some()).ok_or_else(|| not_found(id))?;
    unlocked(&org, user).map(|()| org)
}

/// Refuses an organisation that the caller has locked and not opened
fn unlocked(org: &Org, user: &str) -> Result<(), CepError> {
    if let Some(bar) = lock::of_org(&org.id, user) { return Err(super::lock::closed(&bar, user)); }
    lock::used_org(&org.id, user);
    Ok(())
}

/// Refuses its new name and its deletion to everybody else while its owner keeps it locked
fn not_kept(org: &Org, user: &str) -> Result<(), CepError> {
    lock::kept_by_owner(org, user).map_or(Ok(()), |bar| Err(super::lock::closed(&bar, user)))
}

/// The organisation if the caller is one of its admins
pub(super) fn admin_org(user: &str, id: &str) -> Result<Org, CepError> {
    let org = member_org(user, id)?;
    if !org.is_admin(user) {
        return Err(CepError::forbidden("org_admin"));
    }
    Ok(org)
}

/// Changes an organisation the caller is an admin of, in one step with the check
pub(super) fn changed(user: &str, id: &str, change: impl FnOnce(&mut Org) -> Result<(), CepError>) -> Result<Org, CepError> {
    let changed = directory::change_org(id, |org| match org.role_of(user) {
        None => Err(not_found(&org.id)),
        Some("owner" | "admin") => unlocked(org, user).and_then(|()| change(org)),
        Some(_) => Err(CepError::forbidden("org_admin")),
    });
    changed.map_err(failed)?.ok_or_else(|| not_found(id))?
}

/// The same for a change any member may make; `change` has checked what it is
pub(super) fn changed_by_member(user: &str, id: &str, change: impl FnOnce(&mut Org) -> Result<(), CepError>) -> Result<Org, CepError> {
    let changed = directory::change_org(id, |org| if org.role_of(user).is_some_and(|role| role != "viewer") { unlocked(org, user).and_then(|()| change(org)) } else { Err(CepError::forbidden("write")) });
    changed.map_err(failed)?.ok_or_else(|| not_found(id))?
}

/// Organisations as their own members see them: each person with the name they have on this Engine, and the
/// version of their picture when it is shown there (`users.picture`). Only for a caller who belongs to every
/// one of them
fn orgs_json(orgs: &[Org]) -> Vec<Value> {
    let mut people: HashMap<String, Option<User>> = HashMap::new();
    // No name is no reason to keep the organisation back: a user that is gone or cannot be read has null
    let mut person = |id: &str| people.entry(id.into()).or_insert_with(|| directory::user(id).ok().flatten()).clone().unwrap_or_default();
    let name = |user: &User| (!user.name.is_empty()).then(|| user.name.clone());
    let shown = orgs.iter().map(|org| {
        let mut value = serde_json::to_value(org).unwrap_or(Value::Null);
        value.as_object_mut().map(|fields| fields.remove("teams_version"));
        value["personal"] = json!(org.id == directory::personal_org(&org.owner));
        let owner = person(&org.owner);
        (value["owner_name"], value["owner_picture"]) = (json!(name(&owner)), json!(owner.picture));
        for (member, shown) in org.members.iter().zip(value["members"].as_array_mut().into_iter().flatten()) {
            let user = person(&member.user);
            (shown["name"], shown["picture"]) = (json!(name(&user)), json!(user.picture.as_ref().filter(|_| directory::shows_picture(&user, org))));
        }
        value
    });
    shown.collect()
}

/// The organisations of `user`. Of one they have locked only what the list shows
fn list_json(orgs: &[Org], user: &str) -> Vec<Value> {
    let mut shown = orgs_json(orgs);
    for (org, value) in orgs.iter().zip(&mut shown) {
        if lock::of_org(&org.id, user).is_none() { continue; }
        value["locked"] = json!(true);
        value["about"] = json!("");
        for list in ["members", "teams"] { value[list] = json!([]); }
    }
    shown
}

pub(super) fn org_json(org: &Org) -> Value {
    orgs_json(std::slice::from_ref(org)).pop().unwrap_or_default()
}

/// Takes the user out of the organisation; `in_it`: they have to be a member of it now
fn take_out(caller: &str, org_id: &str, user: &str, in_it: bool) -> Result<Org, CepError> {
    changed(caller, org_id, |org| {
        if in_it && !org.members.iter().any(|member| member.user == user) {
            return Err(no_member());
        }
        org.drop_member(user);
        Ok(())
    })
    .inspect(|org| left(org, user))
}

/// What a user who is out of the organisation had locked there
pub(super) fn left(org: &Org, user: &str) {
    if let Err(error) = lock::hand_over(org, user) { tracing::warn!("The locks of {user} in {} were not handed over: {error:#}", org.id); }
}

fn no_member() -> CepError {
    CepError::not_found("member_not_found", "This user is not a member of the organisation: nothing was changed. Its owner cannot be taken out")
}

/// Takes the user out and ends their keys, or changes nothing. The keys go first: if the Engine stops in
/// between, the person is locked out and the same call finishes it
async fn take_out_with_keys(ctx: &CallCtx, call: &Call, p: Remove) -> Result<Value, CepError> {
    if !call.principal.owner {
        let data = json!({ "type": "forbidden", "needs": "owner" });
        return Err(CepError::new(FORBIDDEN, "Only the Engine's owner ends API keys: nothing was changed. Without `end_keys` the user is taken out and keeps their keys", Some(data)));
    }
    if p.user_id == directory::LOCAL_USER {
        return Err(CepError::invalid_params("The access of the Engine's owner is not ended: nothing was changed", Vec::new(), None));
    }
    // Held to the end, as in `tokens.*`: two changes at once would lose one of them
    let mut held = ctx.state.permission_schema.write().await;
    let (caller, org_id, user) = (user_of(call), p.org_id.clone(), p.user_id.clone());
    blocking(move || if admin_org(&caller, &org_id)?.members.iter().any(|member| member.user == user) { Ok(()) } else { Err(no_member()) }).await?;
    let (before, mut schema) = (held.clone(), held.clone());
    let keys = std::mem::take(&mut schema.api_auth.tokens);
    let (ended, kept): (Vec<_>, Vec<_>) = keys.into_iter().partition(|key| key.user_id() == p.user_id);
    schema.api_auth.tokens = kept;
    if !ended.is_empty() {
        schema.save().map_err(super::tokens::save_error)?;
        *held = schema;
    }
    let caller = user_of(call);
    let org = match blocking(move || take_out(&caller, &p.org_id, &p.user_id, true)).await {
        Ok(org) => org,
        Err(error) if ended.is_empty() => return Err(error),
        Err(error) => {
            before.save().map_err(|_| CepError::unavailable("settings_not_saved", "The user's keys are ended, but the user is still in the organisation: send the call again"))?;
            *held = before;
            return Err(error);
        }
    };
    let names: Vec<&str> = ended.iter().map(|key| key.name.as_str()).collect();
    let note = if names.is_empty() { "The user had no API key" } else { "These keys are ended for the whole Engine: they open nothing any more, in the user's other organisations and their Personal too" };
    let mut reply = org_json(&org);
    reply["ended_keys"] = json!({ "names": names, "everywhere": true, "note": note });
    Ok(reply)
}

pub(super) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, CepError> + Send + 'static) -> Result<T, CepError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| CepError::internal("organisations"))?
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let org_example = json!({ "id": "org_acme", "name": "Acme", "owner": "u_owner", "owner_name": "Owner", "owner_picture": null, "members": [{ "user": "u_sita", "role": "member", "name": "Sita", "picture": "9f2b61c07de4a853" }], "created": "2026-12-03T10:00:00.000Z", "personal": false });
    let mut org_left = org_example.clone();
    org_left["members"] = json!([{ "user": "u_ravi", "role": "member", "name": "Ravi", "picture": null }]);
    org_left["ended_keys"] = json!({ "names": ["sita"], "everywhere": true, "note": "These keys are ended for the whole Engine: they open nothing any more, in the user's other organisations and their Personal too" });
    let mut org_with_rules = org_example.clone();
    org_with_rules["rules"] = json!("Answer in English.");
    registry
        .add(
            "users.me",
            Meta::new(Scope::Read, "The calling user and the organisations they belong to").example(
                json!({}),
                json!({ "user": { "id": "u_owner", "name": "Owner" }, "orgs": [{ "id": "org_u_owner", "name": "Owner (personal)", "role": "admin", "personal": true }] }),
            ),
            |_: CallCtx, call: Call, _: Empty| async move {
                let user = user_of(&call);
                blocking(move || {
                    let me = directory::ensure_user(&user).map_err(failed)?;
                    let orgs: Vec<Value> = directory::orgs_of(&user).map_err(failed)?
                        .iter()
                        .map(|o| json!({ "id": o.id, "name": o.name, "role": o.role_of(&user), "personal": o.id == directory::personal_org(&o.owner), "logo": o.logo, "deleting_after": o.deleting_after, "locked": lock::of_org(&o.id, &user).is_some() }))
                        .collect();
                    Ok(json!({ "user": me, "working_org": directory::working_org(&user).map_err(failed)?, "orgs": orgs }))
                })
                .await
            },
        )
        .add(
            "users.switch",
            Meta::new(Scope::Write, "Switches the organisation the caller works in (profile switch); new sessions go there")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .example(json!({ "org_id": "org_acme" }), json!({ "working_org": "org_acme" })),
            |_: CallCtx, call: Call, p: Switch| async move {
                let user = user_of(&call);
                blocking(move || {
                    directory::ensure_user(&user).map_err(failed)?;
                    if let Some(org) = &p.org_id {
                        member_org(&user, org)?;
                        directory::note_joined(&user, org).map_err(failed)?;
                    }
                    directory::update_user(&user, |me| me.active_org = p.org_id).map_err(failed)?;
                    Ok(json!({ "working_org": directory::working_org(&user).map_err(failed)? }))
                })
                .await
            },
        )
        .add(
            "users.list",
            Meta::new(Scope::Admin, "Every user this Engine knows").owner_only().example(json!({}), json!({ "users": [{ "id": "u_owner", "name": "Owner" }] })),
            |_: CallCtx, _: Call, _: Empty| async move { blocking(|| Ok(json!({ "users": directory::list_users().map_err(failed)? }))).await },
        )
        .add(
            "orgs.list",
            Meta::new(Scope::Read, "Organisations the caller belongs to, with the names of their people. One the caller has locked has `locked` and no people, teams or text (`lock.open`)").example(json!({}), json!({ "orgs": [org_example.clone()] })),
            |_: CallCtx, call: Call, _: Empty| async move {
                let user = user_of(&call);
                blocking(move || {
                    directory::ensure_user(&user).map_err(failed)?;
                    Ok(json!({ "orgs": list_json(&directory::orgs_of(&user).map_err(failed)?, &user) }))
                })
                .await
            },
        )
        .add(
            "orgs.get",
            Meta::new(Scope::Read, "One organisation the caller belongs to, with the names of its people and its rules (AGENTS.md)")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .example(json!({ "org_id": "org_acme" }), org_with_rules),
            |_: CallCtx, call: Call, p: OrgId| async move {
                let user = user_of(&call);
                blocking(move || {
                    let org = member_org(&user, &p.org_id)?;
                    let mut value = org_json(&org);
                    value["rules"] = json!(directory::org_rules(&org.id).map_err(failed)?);
                    Ok(value)
                })
                .await
            },
        )
        .add(
            "orgs.create",
            Meta::new(Scope::Write, "Makes an organisation; the caller is its owner and admin")
                .error(-32602, "invalid_params", "The name is empty, or the id is not valid or a personal one (`org_u_`…)")
                .error(-32009, "org_exists", "An organisation with this id exists")
                .example(json!({ "name": "Acme" }), org_example.clone()),
            |_: CallCtx, call: Call, p: Create| async move {
                let user = user_of(&call);
                let name = p.name.trim().to_string();
                if name.is_empty() || name.len() > 200 {
                    return Err(CepError::invalid_params("A name is 1 to 200 characters", Vec::new(), None));
                }
                let id = p.org_id.unwrap_or_else(directory::new_org_id);
                if !id.starts_with("org_") || !directory::valid_id(&id) {
                    return Err(CepError::invalid_params("An organisation id is org_ followed by letters, digits, _ or -", Vec::new(), None));
                }
                if directory::is_personal_org(&id) {
                    return Err(CepError::invalid_params("An organisation id that begins with org_u_ is a user's personal one", Vec::new(), None));
                }
                blocking(move || {
                    directory::ensure_user(&user).map_err(failed)?;
                    if directory::org(&id).map_err(failed)?.is_some() {
                        return Err(CepError::conflict("org_exists", format!("Organisation '{id}' exists")));
                    }
                    let created = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    let org = Org { id, name, owner: user, created, ..Default::default() };
                    directory::save_org(&org).map_err(failed)?;
                    Ok(org_json(&org))
                })
                .await
            },
        )
        .add(
            "orgs.update",
            Meta::new(Scope::Write, "Changes an organisation's name, text, logo, banner, rules or settings (admins); what is not sent stays")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .error(-32602, "invalid_params", "A text is too long, or a picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed")
                .error(-32006, "too_large", "A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed")
                .example(json!({ "org_id": "org_acme", "rules": "Answer in English." }), org_example.clone()),
            |_: CallCtx, call: Call, p: Set| async move {
                let user = user_of(&call);
                if p.about.as_ref().is_some_and(|about| about.chars().count() > MAX_ABOUT) || p.banner_pattern.as_ref().is_some_and(|word| word.len() > 200) {
                    return Err(CepError::invalid_params(format!("`about` is at most {MAX_ABOUT} characters, `banner_pattern` at most 200 bytes"), Vec::new(), None));
                }
                if p.rules.as_ref().is_some_and(|r| r.len() > MAX_RULES) {
                    return Err(CepError::invalid_params("Rules are at most 256 KiB", Vec::new(), None));
                }
                blocking(move || {
                    if p.settings.as_ref().and_then(|settings| settings.default_share.as_deref()).is_some_and(|s| !matches!(s, "owner" | "members" | "org")) {
                        return Err(CepError::invalid_params("`default_share` is owner, members or org", Vec::new(), None));
                    }
                    for picture in [&p.logo, &p.banner].into_iter().flatten().flatten() {
                        super::profile::check_picture(picture)?;
                    }
                    changed(&user, &p.org_id, |org| {
                        if let Some(name) = p.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && *n != org.name) {
                            not_kept(org, &user)?;
                            org.name = name;
                        }
                        if let Some(about) = p.about {
                            org.about = about.trim().to_string();
                        }
                        if let Some(pattern) = p.banner_pattern {
                            org.banner_pattern = Some(pattern).filter(|word| !word.is_empty());
                        }
                        if let Some(settings) = p.settings {
                            org.settings.replace(settings);
                        }
                        Ok(())
                    })?;
                    let org = super::org_teams::set_pictures(&user, &p.org_id, [(OrgPicture::Logo, p.logo), (OrgPicture::Banner, p.banner)])?;
                    if let Some(rules) = p.rules {
                        directory::set_org_rules(&org.id, &rules).map_err(failed)?;
                    }
                    Ok(org_json(&org))
                })
                .await
            },
        )
        .add(
            "orgs.add_member",
            Meta::new(Scope::Write, "Adds a user to an organisation, or changes their role (admins)")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .example(json!({ "org_id": "org_acme", "user_id": "u_sita", "role": "member" }), org_example.clone()),
            |_: CallCtx, call: Call, p: MemberParams| async move {
                let user = user_of(&call);
                let role = p.role.unwrap_or_else(|| "member".into());
                if !directory::ROLES.contains(&role.as_str()) || !directory::valid_id(&p.user_id) || directory::is_team(&p.user_id) {
                    return Err(CepError::invalid_params("`role` is admin, member or viewer; `user_id` is a user id", Vec::new(), None));
                }
                blocking(move || {
                    let org = admin_org(&user, &p.org_id)?;
                    if org.id == directory::personal_org(&org.owner) {
                        return Err(CepError::invalid_params("A personal organisation has no other members", Vec::new(), None));
                    }
                    directory::ensure_user(&p.user_id).map_err(failed)?;
                    let added = p.user_id.clone();
                    let org = changed(&user, &p.org_id, |org| {
                        let before = org.members.iter().position(|m| m.user == p.user_id).map(|at| org.members.remove(at));
                        if p.user_id != org.owner {
                            let member = before.unwrap_or_else(|| Member::new(p.user_id, ""));
                            org.members.push(Member { role, ..member });
                        }
                        Ok(())
                    })?;
                    // Anybody may add anybody to their own organisation: only the Engine's owner speaks for the user
                    if call.principal.owner {
                        directory::note_joined(&added, &org.id).map_err(failed)?;
                    }
                    Ok(org_json(&org))
                })
                .await
            },
        )
        .add(
            "orgs.remove_member",
            Meta::new(Scope::Write, "Takes a user out of an organisation (admins); their sessions stay theirs. With `end_keys` the Engine's owner also ends their API keys, everywhere")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32004, "member_not_found", "With `end_keys`: the user is not a member of the organisation; nothing was changed")
                .error(-32002, "forbidden", "The caller is not an admin of the organisation, or sent `end_keys` and is not the Engine's owner; nothing was changed")
                .error(-32602, "invalid_params", "`end_keys` for the Engine's owner; nothing was changed")
                .error(-32010, "settings_not_saved", "With `end_keys`: permission.json could not be written; the user is still a member, and the message says if their keys are ended")
                .example(json!({ "org_id": "org_acme", "user_id": "u_sita", "end_keys": true }), org_left),
            |ctx: CallCtx, call: Call, p: Remove| async move {
                if p.end_keys {
                    return take_out_with_keys(&ctx, &call, p).await;
                }
                let user = user_of(&call);
                blocking(move || Ok(org_json(&take_out(&user, &p.org_id, &p.user_id, false)?))).await
            },
        )
        .add(
            "orgs.delete",
            Meta::new(Scope::Write, "Marks an organisation for deletion after its `delete_after_days` setting (default 30) (admins); nothing is removed now, users and their other organisations stay")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .error(-32602, "invalid_params", "A personal organisation is not deleted")
                .example(json!({ "org_id": "org_acme" }), json!({ "id": "org_acme", "deleting_after": "2027-01-02T10:00:00.000Z" })),
            |ctx: CallCtx, call: Call, p: OrgId| async move {
                let user = user_of(&call);
                // Held to the end, so that no invitation is made or accepted in between
                let mut held = ctx.state.permission_schema.write().await;
                let id = blocking(move || {
                    let org = admin_org(&user, &p.org_id)?;
                    not_kept(&org, &user)?;
                    if org.id == directory::personal_org(&org.owner) {
                        return Err(CepError::invalid_params("A personal organisation is not deleted", Vec::new(), None));
                    }
                    Ok(org.id)
                })
                .await?;
                // An invitation left here would open a later organisation with the same id
                if held.api_auth.invites.iter().any(|invite| invite.org == id) {
                    let mut schema = held.clone();
                    schema.api_auth.invites.retain(|invite| invite.org != id);
                    schema.save().map_err(super::tokens::save_error)?;
                    *held = schema;
                }
                blocking(move || Ok(org_json(&directory::mark_deleting(&id).map_err(failed)?))).await
            },
        );
}

/// How often the server looks for organisations whose deletion date has passed
const REMOVAL_CHECK: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Removes the organisations whose `deleting_after` has passed (`orgs.delete` set it from the org's
/// `delete_after_days`). Its projects first go back to their owners' Personal with what lies in them, their
/// chats to those who own them; then every other session of the org goes (with its agents, blobs and saved
/// KV), then the org's folder. Users stay. Returns the removed org ids with how many sessions went.
pub(crate) fn remove_due_orgs(now: chrono::DateTime<chrono::Utc>) -> Vec<(String, usize)> {
    let mut removed = Vec::new();
    let due = match directory::orgs_due(now) {
        Ok(due) => due,
        Err(error) => { tracing::warn!("Organisation cleanup read failed: {error:#}"); return removed; }
    };
    for org in due {
        match cluaiz_agents::workspace::org_end::projects_to_personal(&org.id) {
            Ok(0) => {}
            Ok(moved) => tracing::info!("[Orgs] {}: {moved} projects went back to their owners", org.id),
            // Kept whole: the next check goes on
            Err(error) => { tracing::warn!("[Orgs] {} not removed, a project could not leave it: {error:#}", org.id); continue; }
        }
        let sessions: Vec<String> = cluaiz_agents::memory::all_sessions(None)
            .into_iter()
            .filter(|h| directory::org_of(h) == org.id && !h.id.contains("/agents/"))
            .map(|h| h.id)
            .collect();
        let mut gone = 0;
        let mut failed = false;
        for session in &sessions {
            match super::memory::delete_session(session, Some(cluaiz_core::DeleteMode::Permanent)) {
                Ok(_) => gone += 1,
                Err(e) => {
                    failed = true;
                    tracing::warn!("⚠️ [Orgs] {}: session {} not removed: {}", org.id, session, e.message);
                }
            }
        }
        // A session that could not be removed keeps the org, so the next check tries again
        if failed {
            continue;
        }
        match directory::remove_org(&org.id) {
            Ok(()) => {
                tracing::info!("🗑️ [Orgs] {} removed after its deletion date ({} sessions)", org.id, gone);
                removed.push((org.id, gone));
            }
            Err(e) => tracing::warn!("⚠️ [Orgs] {} not removed: {}", org.id, e),
        }
    }
    removed
}

/// At start and then every hour: removes organisations past their deletion date, and what users had in one that they
/// left as long ago
pub async fn removal_job() {
    let mut tick = tokio::time::interval(REMOVAL_CHECK);
    loop {
        tick.tick().await;
        let _ = tokio::task::spawn_blocking(|| {
            let now = chrono::Utc::now();
            remove_due_orgs(now);
            match directory::remove_left(now) {
                Ok(gone) => gone.iter().for_each(|folder| tracing::info!("🗑️ [Orgs] {} removed: its user left", folder.display())),
                Err(error) => tracing::warn!("⚠️ [Orgs] Folders of users who left were not removed: {error:#}"),
            }
        }).await;
    }
}

#[cfg(test)]
#[path = "test_org_removal.rs"]
mod removal_tests;
