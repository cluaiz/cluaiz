//! `invites.*`: how a person comes into an organisation. An admin makes an invitation with a role and an
//! end date and gives its code to the person. The code works once. Who already signs in accepts it with
//! their own key; a person without a key sends the code itself as the Bearer token
//! (`auth::Caller::Invited`) and gets a user and a key in the reply.
//!
//! Every change holds the write lock of the permissions from its first read to its save, so that one code
//! sent twice at the same moment is accepted once.

use super::orgs::{admin_org, blocking, failed, not_found};
use super::sessions::user_of;
use super::tokens::save_error;
use crate::cep::CallCtx;
use chrono::{DateTime, Duration, Utc};
use cluaiz_agents::memory::directory::{self, Member, Org};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use cluaiz_core::Settings;
use cluaiz_security::api_keys::{hash_key, ApiAuth, ApiToken};
use cluaiz_security::invites::{new_code, Invite};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

/// Open invitations of one organisation: every sign-in with a wrong key is compared with all of them
const MAX_OPEN: usize = 100;
const MAX_DAYS: u32 = 365;
const MAX_NAME: usize = 100;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    /// The organisation
    org_id: String,
    /// `admin`, `member` or `viewer` (default member)
    #[serde(default)]
    role: Option<String>,
    /// The person's name, at most 100 characters; they may change it when they accept
    #[serde(default)]
    name: Option<String>,
    /// Days until the invitation ends, 1 to 365. Default: the setting `auth.invite_days` (7)
    #[serde(default)]
    expires_in_days: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OrgId {
    /// The organisation
    org_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Cancel {
    /// The organisation
    org_id: String,
    /// The invitation's `id` in `invites.list`
    invite_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Show {
    /// The invitation code. Left out when the code is the Bearer token of the call
    #[serde(default)]
    code: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Accept {
    /// The invitation code. Left out when the code is the Bearer token of the call
    #[serde(default)]
    code: Option<String>,
    /// The name of a new person, at most 100 characters. Default: the name in the invitation
    #[serde(default)]
    name: Option<String>,
}

fn bad(message: impl Into<String>) -> CepError {
    CepError::invalid_params(message, Vec::new(), None)
}

fn no_invite() -> CepError {
    CepError::not_found("invite_not_found", "No open invitation: it was used, cancelled or has ended")
}

/// The name of a person as it is kept: one line of at most 100 characters, without spaces around it
pub(super) fn name_of(text: Option<String>) -> Result<String, CepError> {
    let name = text.unwrap_or_default().trim().to_string();
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(bad("A name is at most 100 characters in one line"));
    }
    Ok(name)
}

/// The invitation id of a caller who signed in with the code itself
fn invited(call: &Call) -> Option<&str> {
    call.principal.id.strip_prefix("invite:")
}

/// The invitation of the call and its organisation, if both still stand: the one who made the
/// invitation must still be an admin there
async fn open(call: &Call, code: Option<&str>, auth: &ApiAuth, now: DateTime<Utc>) -> Result<(Invite, Org), CepError> {
    let invite = match (invited(call), code) {
        (Some(id), _) => auth.invites.iter().find(|invite| invite.id == id && !invite.is_expired(now)),
        (None, Some(code)) => auth.open_invite(code, now),
        (None, None) => return Err(bad("Send `code`")),
    };
    let invite = invite.cloned().ok_or_else(no_invite)?;
    let (id, by) = (invite.org.clone(), invite.created_by.clone());
    let org = blocking(move || directory::org(&id).map_err(failed)).await?;
    let org = org.filter(|org| org.is_admin(&by) && org.deleting_after.is_none()).ok_or_else(no_invite)?;
    Ok((invite, org))
}

/// A new user with a key of their own, added to `auth`. Returns the user and the reply's key fields
async fn new_person(name: String, auth: &mut ApiAuth, now: DateTime<Utc>) -> Result<(String, Value), CepError> {
    if name.is_empty() {
        return Err(bad("Send `name`: the invitation has none"));
    }
    let settings = Settings::current().auth;
    if auth.tokens.len() >= settings.max_api_keys {
        return Err(CepError::conflict("token_limit", "This Engine has no free API key (setting auth.max_api_keys). Ask the one who invited you; the invitation stays open"));
    }
    let token = ApiAuth::generate_token();
    let mut key = ApiToken::new(&auth.name_for(&name), &token, settings.key_storage, now);
    let user = blocking(move || directory::new_user(&name).map_err(failed)).await?;
    key.user = Some(user.id.clone());
    let reply = json!({ "token": token, "key_name": key.name });
    auth.add(key).map_err(bad)?;
    Ok((user.id, reply))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    let example = json!({ "id": "inv_5c0e7a91b2d4", "hint": "inv-cluaiz-…9a1f", "org_id": "org_acme", "role": "member", "name": "Sita", "created_by": "u_owner", "new_user": true, "created_at": "2027-01-01T10:00:00+00:00", "expires_at": "2027-01-08T10:00:00+00:00" });
    let mut made = example.clone();
    made["code"] = json!("inv-cluaiz-1f0c…9a1f");
    made["keys_left"] = json!(3);
    registry
        .add(
            "invites.create",
            Meta::new(Scope::Write, "Invites a person to an organisation with a role (admins); the code is in this reply only and works once. An invitation made by the Engine's owner also lets in a person who has no key yet")
                .no_mcp()
                .idempotent(false)
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .error(-32005, "invite_limit", "The organisation has 100 open invitations: cancel one first")
                .error(-32005, "org_deleting", "The organisation is marked for deletion")
                .error(-32602, "invalid_params", "The role, name or number of days is not valid, or the organisation is a personal one")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "org_id": "org_acme", "role": "member", "name": "Sita" }), made),
            |ctx: CallCtx, call: Call, p: Create| async move {
                let user = user_of(&call);
                let role = p.role.unwrap_or_else(|| "member".into());
                if !directory::ROLES.contains(&role.as_str()) {
                    return Err(bad("`role` is admin, member or viewer"));
                }
                let name = name_of(p.name)?;
                let settings = Settings::current().auth;
                let days = p.expires_in_days.unwrap_or_else(|| settings.invite_days.clamp(1, MAX_DAYS));
                if !(1..=MAX_DAYS).contains(&days) {
                    return Err(bad("`expires_in_days` is 1 to 365"));
                }
                let mut held = ctx.state.permission_schema.write().await;
                let (by, id) = (user.clone(), p.org_id);
                let org = blocking(move || admin_org(&by, &id)).await?;
                if org.id == directory::personal_org(&org.owner) {
                    return Err(bad("A personal organisation has no other members"));
                }
                if org.deleting_after.is_some() {
                    return Err(CepError::conflict("org_deleting", "The organisation is marked for deletion"));
                }
                let now = Utc::now();
                let mut schema = held.clone();
                let auth = &mut schema.api_auth;
                auth.invites.retain(|invite| !invite.is_expired(now));
                if auth.invites.iter().filter(|invite| invite.org == org.id).count() >= MAX_OPEN {
                    return Err(CepError::conflict("invite_limit", "The organisation has 100 open invitations: cancel one first"));
                }
                let (code, hint) = new_code();
                let id: String = uuid::Uuid::new_v4().simple().to_string().chars().take(16).collect();
                let invite = Invite {
                    id: format!("inv_{id}"),
                    hash: hash_key(&code),
                    hint,
                    org: org.id,
                    role,
                    name,
                    created_by: user,
                    // Keys are the owner's to give: a key that is an admin of an organisation could
                    // otherwise make itself more keys, with more than it was given
                    new_user: call.principal.owner,
                    created_at: now.to_rfc3339(),
                    expires_at: (now + Duration::days(i64::from(days))).to_rfc3339(),
                };
                let mut reply = invite.public();
                reply["code"] = json!(code);
                if invite.new_user {
                    reply["keys_left"] = json!(settings.max_api_keys.saturating_sub(auth.tokens.len()));
                }
                auth.invites.push(invite);
                schema.save().map_err(save_error)?;
                *held = schema;
                Ok(reply)
            },
        )
        .add(
            "invites.list",
            Meta::new(Scope::Read, "The open invitations of an organisation (admins); never a code")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .example(json!({ "org_id": "org_acme" }), json!({ "invites": [example.clone()] })),
            |ctx: CallCtx, call: Call, p: OrgId| async move {
                let user = user_of(&call);
                let org = blocking(move || admin_org(&user, &p.org_id)).await?;
                let now = Utc::now();
                let schema = ctx.state.permission_schema.read().await;
                let open = schema.api_auth.invites.iter().filter(|invite| invite.org == org.id && !invite.is_expired(now));
                Ok(json!({ "invites": open.map(Invite::public).collect::<Vec<_>>() }))
            },
        )
        .add(
            "invites.cancel",
            Meta::new(Scope::Write, "Ends an open invitation of an organisation (admins): its code stops working at once")
                .error(-32004, "org_not_found", "No such organisation, or the caller is not a member")
                .error(-32004, "invite_not_found", "The organisation has no open invitation with this id")
                .error(-32003, "forbidden", "The caller is not an admin of the organisation")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "org_id": "org_acme", "invite_id": "inv_5c0e7a91b2d4" }), json!({ "cancelled": "inv_5c0e7a91b2d4" })),
            |ctx: CallCtx, call: Call, p: Cancel| async move {
                let user = user_of(&call);
                let org = blocking(move || admin_org(&user, &p.org_id)).await?;
                let mut held = ctx.state.permission_schema.write().await;
                let mut schema = held.clone();
                let invites = &mut schema.api_auth.invites;
                let at = invites.iter().position(|invite| invite.org == org.id && invite.id == p.invite_id).ok_or_else(no_invite)?;
                let gone = invites.remove(at);
                schema.save().map_err(save_error)?;
                *held = schema;
                Ok(json!({ "cancelled": gone.id }))
            },
        )
        .add(
            "invites.show",
            Meta::new(Scope::Read, "What an invitation code is for, before it is accepted: the organisation, the role and the end date")
                .no_mcp()
                .error(-32004, "invite_not_found", "The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin")
                .error(-32602, "invalid_params", "No `code` was sent")
                .example(json!({ "code": "inv-cluaiz-1f0c…9a1f" }), json!({ "org_id": "org_acme", "org_name": "Acme", "role": "member", "name": "Sita", "new_user": true, "expires_at": "2027-01-08T10:00:00+00:00" })),
            |ctx: CallCtx, call: Call, p: Show| async move {
                let auth = ctx.state.permission_schema.read().await.api_auth.clone();
                let (invite, org) = open(&call, p.code.as_deref(), &auth, Utc::now()).await?;
                Ok(json!({ "org_id": org.id, "org_name": org.name, "role": invite.role, "name": invite.name, "new_user": invite.new_user, "expires_at": invite.expires_at }))
            },
        )
        .add(
            "invites.accept",
            Meta::new(Scope::Write, "Accepts an invitation, once. A caller with a key joins the organisation as the user they are. A person without a key sends the code as the Bearer token: they get a user and an API key, which is in this reply")
                .no_mcp()
                .idempotent(false)
                .error(-32004, "invite_not_found", "The code is wrong, used, cancelled or has ended, or the one who made it is no longer an admin")
                .error(-32005, "already_member", "The caller is in the organisation already; the invitation stays open")
                .error(-32005, "sign_in_first", "Only a person who already has a key can accept this invitation; it stays open")
                .error(-32005, "token_limit", "The Engine has no free API key (`auth.max_api_keys`); the invitation stays open")
                .error(-32602, "invalid_params", "No `code` was sent, or a new person has no name")
                .error(-32010, "settings_not_saved", "permission.json could not be written")
                .example(json!({ "name": "Sita" }), json!({ "org_id": "org_acme", "org_name": "Acme", "role": "member", "user": "u_3f9ac01d5e7b2468", "token": "sk-cluaiz-1f0c…", "key_name": "sita" })),
            |ctx: CallCtx, call: Call, p: Accept| async move {
                let name = name_of(p.name)?;
                let now = Utc::now();
                let mut held = ctx.state.permission_schema.write().await;
                let (invite, org) = open(&call, p.code.as_deref(), &held.api_auth, now).await?;
                let mut schema = held.clone();
                schema.api_auth.invites.retain(|open| open.id != invite.id);
                let (user, mut reply) = if invited(&call).is_some() {
                    if !invite.new_user {
                        return Err(CepError::conflict("sign_in_first", "This invitation is for a person who already has a key here: sign in with it and send `code`"));
                    }
                    new_person(if name.is_empty() { invite.name } else { name }, &mut schema.api_auth, now).await?
                } else {
                    let user = user_of(&call);
                    if org.role_of(&user).is_some() {
                        return Err(CepError::conflict("already_member", "You are in this organisation already; the invitation stays open"));
                    }
                    (user, json!({}))
                };
                let (id, role, joined) = (org.id.clone(), invite.role.clone(), user.clone());
                blocking(move || {
                    directory::note_joined(&joined, &id).map_err(failed)?;
                    // Read again: a member may have been added since
                    let added = directory::change_org(&id, |org| {
                        if org.role_of(&joined).is_none() {
                            org.members.push(Member::new(joined, role));
                        }
                        Ok::<_, CepError>(())
                    });
                    added.map_err(failed)?.ok_or_else(|| not_found(&id))?.map(|_| ())
                })
                .await?;
                if let Err(error) = schema.save() {
                    // The code stays good, so the person must not be a member yet
                    let (id, joined) = (org.id, user);
                    blocking(move || {
                        directory::change_org(&id, |org| {
                            org.drop_member(&joined);
                            Ok::<_, CepError>(())
                        })
                        .map_err(failed)?;
                        Ok(())
                    })
                    .await?;
                    return Err(save_error(error));
                }
                *held = schema;
                reply["org_id"] = json!(org.id);
                reply["org_name"] = json!(org.name);
                reply["role"] = json!(invite.role);
                reply["user"] = json!(user);
                Ok(reply)
            },
        );
}
