//! `sessions.*` for session lists and pages: session headers (title, project, the App's own fields), a page
//! of events from the end, the App's message view (`app.message` events) and session blobs. The session
//! lives in the stores its storage rule names (`storage.*`); these methods read and write there.

use crate::cep::CallCtx;
use cluaiz_agents::memory::{app_messages, directory, lock, store_for, SessionFilter, SessionHeader, EventStore, HeaderChange, NewEvent};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

/// Largest blob in one call (bytes, before base64)
const MAX_BLOB: usize = 64 * 1024 * 1024;
/// Most messages in one `sessions.put_messages`
const MAX_MESSAGES: usize = 100_000;
/// How long one `sessions.files` works on lists that are not made yet, before it answers with the others
const FILES_BUDGET: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Sessions {
    /// Only the sessions of this project
    #[serde(default)]
    project_id: Option<String>,
    /// Only the sessions of this organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Only the sessions whose header names this session as `parent`, nested ones included (an
    /// automation's runs and chats: `auto_<project key>_<name>`)
    #[serde(default)]
    parent: Option<String>,
    /// Only the sessions of this kind or these kinds: `chat` (also a header without a kind), `agent`,
    /// `run`, `automation`. An empty list keeps every kind
    #[serde(default)]
    kind: Option<Kinds>,
    /// Most sessions (default 500, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Files {
    /// Only the chats of this project
    #[serde(default)]
    project_id: Option<String>,
    /// Part of the file's name, in any case
    #[serde(default)]
    query: Option<String>,
    /// The start of the media type: `image/`, `application/pdf`
    #[serde(rename = "type", default)]
    kind: Option<String>,
    /// Most files (default 50, at most 500)
    #[serde(default)]
    limit: Option<usize>,
    /// `next` of the page before
    #[serde(default)]
    after: Option<String>,
}

/// One session kind, or a list of them
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
enum Kinds {
    One(String),
    Many(Vec<String>),
}

impl Kinds {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(kind) => vec![kind],
            Self::Many(kinds) => kinds,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SessionId {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetHeader {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// New title; null clears it; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    title: Option<Option<String>>,
    /// The project the session belongs to; null: no project; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    project_id: Option<Option<String>>,
    /// The app's own fields for this session (pinned, tags, model, …), replaced whole; null clears
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<Value>")]
    app: Option<Option<Value>>,
    /// The organisation the session belongs to (one the caller is a member of); a new session gets
    /// the caller's personal organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Who may open it: `owner`, `members` (the users in `members`) or `org` (every member of its
    /// organisation). Only its owner or an admin of its organisation changes this
    #[serde(default)]
    share: Option<String>,
    /// Users who may open it when `share` is `members`, and teams of its organisation (`orgs.create_team`)
    #[serde(default)]
    members: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateSession {
    /// Title
    #[serde(default)]
    title: Option<String>,
    /// The project the session belongs to
    #[serde(default)]
    project_id: Option<String>,
    /// The organisation (one the caller is a member of); when left out the project's, if the caller is in it, else the caller's working organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Who may open it: `owner`, `members` or `org`; the organisation's `default_share` when left out
    #[serde(default)]
    share: Option<String>,
    /// Users and teams of the organisation who may open it when `share` is `members`; a chat made for a team names
    /// the team here
    #[serde(default)]
    members: Option<Vec<String>>,
    /// A chat with the caller's Assistant: only the caller opens it, it is never shared
    #[serde(default)]
    assistant: bool,
    /// `chat` (default) or `run`; an agent's session is made by `agents.set`
    #[serde(default)]
    kind: Option<String>,
}

/// A list for `members`, which names users and teams by their ids
fn check_members(members: &[String]) -> Result<(), CepError> {
    match members.iter().any(|member| !directory::valid_id(member)) {
        true => Err(CepError::invalid_params("A member is a user id or a team id", Vec::new(), None)),
        false => Ok(()),
    }
}

/// A field that is present (even as null) becomes `Some`
fn some<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageParams {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Events before this seq; the newest when left out
    #[serde(default)]
    before_seq: Option<u64>,
    /// Most events (default 100, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Messages {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Most messages, counted from the end (all when left out)
    #[serde(default)]
    limit: Option<usize>,
    /// Skip this many of the newest messages first (older pages)
    #[serde(default)]
    offset: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutMessages {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Message objects, each with a string `id`: new ones are added, changed ones get a new version
    messages: Vec<Value>,
    /// The list is the whole session: messages missing from it are deleted from the view
    #[serde(default)]
    replace: bool,
    /// The same value on a retry: what the first try stored is not stored again
    #[serde(default)]
    write_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutBlob {
    /// The session the blob belongs to (its store keeps the blob)
    session_id: String,
    /// The bytes, base64
    base64: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetBlob {
    /// The session the blob belongs to
    session_id: String,
    /// `sha256:<hex>` from `sessions.put_blob`, `sessions.files` or an event
    #[serde(rename = "ref")]
    reference: String,
}

fn store_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("session_store_unavailable", format!("The session store could not be used: {e}"))
}

fn store(session: &str) -> Arc<dyn EventStore> {
    store_for(session)
}

/// The user a call acts for: the owner token is the local user; any other caller (a named token,
/// an extension) is its own user, so it never sees the owner's sessions
pub(crate) fn user_of(call: &Call) -> String {
    call.principal.user.clone()
}

/// Refuses a session the caller may not open, as "not found" (its existence is not told), and a
/// session that does not exist: new sessions come only from `sessions.create` (and `agents.set` for an
/// agent's own session), so an id a client made up never becomes a folder.
pub(crate) async fn gate(call: &Call, session: &str) -> Result<(), CepError> {
    check(call, session, false).await
}

/// `gate`, for a method that writes to the session: a viewer of its organisation, who may read it, is
/// refused (`-32002`, needs `write`)
pub(crate) async fn gate_write(call: &Call, session: &str) -> Result<(), CepError> {
    check(call, session, true).await
}

/// The refusal of a stored session: unknown to who has no role in it; locked ([`lock::of`]) for who has one
fn may(header: &SessionHeader, user: &str, write: bool) -> Result<(), CepError> {
    let role = directory::access_behind_lock(header, user).ok_or_else(|| CepError::not_found("session_not_found", format!("No session '{}'", header.id)))?;
    if let Some(bar) = lock::of(header, user) { return Err(super::lock::closed(&bar, user)); }
    if write && role == "viewer" { return Err(CepError::forbidden("write")); }
    lock::used(header, user);
    Ok(())
}

async fn check(call: &Call, session: &str, write: bool) -> Result<(), CepError> {
    let (user, session) = (user_of(call), session.to_string());
    tokio::task::spawn_blocking(move || {
        let _ = directory::ensure_user(&user);
        let store = store(&session);
        match store.header(&session).map_err(store_error)? {
            Some(header) => may(&header, &user, write),
            // A log written before headers existed is still a session; it is claimed on its next write
            None if store.last_seq(&session).map_err(store_error)? > 0 => Ok(()),
            None => Err(unknown_session(&session)),
        }
    })
    .await
    .map_err(|_| CepError::internal("session access"))?
}

/// `gate`, for what is kept by a chat's id without a session (a temporary chat's tools and reports): only a
/// session of someone else is refused
pub(crate) async fn gate_known(call: &Call, session: &str) -> Result<(), CepError> {
    if call.principal.owner && lock::none() {
        return Ok(());
    }
    check_known(call, session, false).await
}

/// `gate_known` for everybody; with `write` also a viewer of the session is refused
pub(crate) async fn check_known(call: &Call, session: &str, write: bool) -> Result<(), CepError> {
    let (user, session) = (user_of(call), session.to_string());
    tokio::task::spawn_blocking(move || {
        let _ = directory::ensure_user(&user);
        match store(&session).header(&session).map_err(store_error)? {
            Some(header) => may(&header, &user, write),
            None => Ok(()),
        }
    })
    .await
    .map_err(|_| CepError::internal("session access"))?
}

/// The project decides where a chat is kept, so only who may open it puts a chat there. Without a role
/// it is as unknown as in `projects.get`.
fn check_project(user: &str, project: &str) -> Result<(), CepError> {
    match cluaiz_agents::workspace::may_name_project(user, project).map_err(store_error)? {
        true => Ok(()),
        false => Err(CepError::not_found("project_not_found", "No project with this id")),
    }
}

/// The error for a session id the Engine did not make
pub(crate) fn unknown_session(session: &str) -> CepError {
    CepError::not_found("session_not_found", format!("No session '{session}'. Make one with sessions.create and use the id it returns"))
}

/// A session that names no owner becomes the user's, in the organisation they work in
fn claim(store: &dyn EventStore, session: &str, user: &str) -> Result<(), CepError> {
    let header = store.header(session).map_err(store_error)?;
    if header.as_ref().is_none_or(|h| h.owner.is_none()) {
        let org = cluaiz_agents::workspace::org_for_new(user, header.as_ref().and_then(|h| h.project_id.as_deref())).map_err(store_error)?;
        let share = directory::org(&org).map_err(store_error)?.and_then(|o| o.settings.default_share);
        let change = HeaderChange { owner: Some(Some(user.to_string())), share: Some(share), org_id: Some(Some(org)), ..Default::default() };
        store.set_header(session, change).map_err(store_error)?;
    }
    Ok(())
}

fn header_json(header: &SessionHeader) -> Value {
    let mut value = serde_json::to_value(header).unwrap_or(Value::Null);
    if matches!(header.kind.as_deref(), Some("automation" | "run")) {
        value["org_id"] = json!(directory::org_of(header));
    }
    value
}

/// Whether the caller sees the session in a list
fn listed(header: &SessionHeader, user: &str) -> bool {
    header.kind.as_deref() != Some(cluaiz_agents::memory::embeddings::MEMORY_KIND) && directory::may_open(header, user)
}

/// A chat with a lock of its own that is closed now: that it is there and who locked it, not what it is. The chats of
/// a locked project or organisation are not named at all
fn locked_json(header: &SessionHeader, user: &str) -> Option<Value> {
    let bar = lock::of(header, user).filter(|bar| matches!(bar.thing, lock::Thing::Chat(_)))?;
    let org = directory::org_of(header);
    let outside = lock::of_item(user, std::iter::empty(), header.project_id.as_deref(), &org).is_none();
    let chat = !header.id.contains("/agents/") && header.kind.as_deref() != Some(cluaiz_agents::memory::embeddings::MEMORY_KIND);
    (outside && chat && directory::access_behind_lock(header, user).is_some()).then(|| json!({
        "id": header.id, "title": "Locked chat", "kind": header.kind, "project_id": header.project_id, "org_id": org, "owner": directory::owner_of(header),
        "created": header.created, "updated": header.updated, "last_seq": header.last_seq, "locked": true, "locked_by": bar.by,
    }))
}

fn files(user: &str, p: &Files) -> Value {
    use cluaiz_agents::memory::file_index;
    let mut chats = cluaiz_agents::memory::all_sessions_matching(&SessionFilter::default());
    file_index::keep_only(&chats);
    // Before anything is read or counted: neither `total` nor `building` tells of a chat of others
    chats.retain(|header| p.project_id.as_ref().is_none_or(|id| header.project_id.as_ref() == Some(id)) && listed(header, user));
    let (lists, building) = file_index::of(&chats, FILES_BUDGET);
    let query = p.query.as_deref().map(|text| text.trim().to_lowercase()).unwrap_or_default();
    let kind = p.kind.as_deref().unwrap_or_default().to_ascii_lowercase();
    let mut rows = Vec::new();
    for (session, list) in &lists {
        for (place, file) in list.files.iter().enumerate() {
            if file.name.to_lowercase().contains(&query) && file.kind.to_ascii_lowercase().starts_with(&kind) {
                rows.push((format!("{}|{session}|{}|{place}", file.date, file.message_id), session, file));
            }
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let total = rows.len();
    if let Some(after) = &p.after {
        rows.retain(|(mark, ..)| mark < after);
    }
    let limit = p.limit.unwrap_or(50).clamp(1, 500);
    let next = if rows.len() > limit { rows.get(limit - 1).map(|(mark, ..)| mark.clone()) } else { None };
    let files: Vec<Value> = rows
        .iter()
        .take(limit)
        .map(|(_, session, file)| {
            let mut row = json!(file);
            row["session_id"] = json!(session);
            row
        })
        .collect();
    json!({ "files": files, "total": total, "next": next, "building": building })
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "sessions.list",
            Meta::new(Scope::Read, "Stored sessions (their headers), most recently updated first. One that is locked now has no title of its own but `locked` and `locked_by` (`lock.open`)").example(
                json!({ "project_id": "office-report" }),
                json!({ "sessions": [{ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 }], "total": 1 }),
            ),
            |_: CallCtx, call: Call, p: Sessions| async move {
                let limit = p.limit.unwrap_or(500).min(5000);
                let user = user_of(&call);
                let filter = SessionFilter { project_id: p.project_id, parent: p.parent, kinds: p.kind.map(Kinds::into_vec).unwrap_or_default() };
                let sessions = tokio::task::spawn_blocking(move || {
                    let mut sessions = cluaiz_agents::memory::all_sessions_matching(&filter);
                    sessions.retain(|h| p.org_id.as_deref().is_none_or(|org| directory::org_of(h) == org));
                    sessions.iter().filter_map(|h| if listed(h, &user) { Some(header_json(h)) } else { locked_json(h, &user) }).collect::<Vec<Value>>()
                })
                    .await
                    .map_err(|_| CepError::internal("sessions.list"))?;
                let total = sessions.len();
                let sessions: Vec<Value> = sessions.into_iter().take(limit).collect();
                Ok(json!({ "sessions": sessions, "total": total }))
            },
        )
        .add(
            "sessions.files",
            Meta::new(Scope::Read, "The files the user sent in the chats the caller may open, newest first, in pages: names and places, not their content")
                .example(
                    json!({ "type": "application/pdf", "limit": 1 }),
                    json!({ "files": [{ "session_id": "s_20261225_101500_k3p9", "message_id": "m3", "name": "budget.pdf", "type": "application/pdf", "size": 48213, "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", "date": "2026-12-25T10:15:02.000Z" }],
                        "total": 7, "next": "2026-12-25T10:15:02.000Z|s_20261225_101500_k3p9|m3|0", "building": false }),
                ),
            |_: CallCtx, call: Call, p: Files| async move {
                let user = user_of(&call);
                tokio::task::spawn_blocking(move || files(&user, &p)).await.map_err(|_| CepError::internal("sessions.files"))
            },
        )
        .add(
            "sessions.header",
            Meta::new(Scope::Read, "A session's header: title, project, times, last seq and the app's own fields")
                .error(-32004, "session_not_found", "The session has no header and no events")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": null, "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 })),
            |_: CallCtx, call: Call, p: SessionId| async move {
                gate(&call, &p.session_id).await?;
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&session);
                    match store.header(&session).map_err(store_error)? {
                        Some(header) => Ok(header_json(&header)),
                        None => {
                            let last = store.last_seq(&session).map_err(store_error)?;
                            if last == 0 {
                                return Err(CepError::not_found("session_not_found", format!("No session '{session}'")));
                            }
                            Ok(json!({ "id": session, "last_seq": last }))
                        }
                    }
                })
                .await
                .map_err(|_| CepError::internal("sessions.header"))?
            },
        )
        .add(
            "sessions.create",
            Meta::new(Scope::Write, "Makes a new session with an id from the Engine (`<where it is made>_<date>_<time>_<4 random>`: `s`, `ps` in a project, `as` with the Assistant, and `os`, `ops`, `ots` of a team, `oas` in an organisation); clients never make session ids")
                .idempotent(false)
                .error(-32602, "invalid_params", "`project_id`, the title, `share`, `members` or `kind` is not valid, an Assistant's chat is shared, or the caller is not a member of `org_id`")
                .error(-32004, "project_not_found", "No project with this id: the caller may not open the one that has it")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "title": "Quarterly report", "project_id": "office-report" }),
                    json!({ "id": "s_20261204_101500_k3p9", "title": "Quarterly report", "project_id": "office-report", "owner": "u_owner", "org_id": "org_u_owner", "kind": "chat", "created": "2026-12-04T10:15:00.000Z", "updated": "2026-12-04T10:15:00.000Z", "last_seq": 0 }),
                ),
            |_: CallCtx, call: Call, p: CreateSession| async move {
                let user = user_of(&call);
                if p.project_id.as_ref().is_some_and(|project| project.is_empty() || project.len() > 128) {
                    return Err(CepError::invalid_params("`project_id` is 1 to 128 characters", Vec::new(), None));
                }
                if p.title.as_ref().is_some_and(|t| t.len() > 500) {
                    return Err(CepError::invalid_params("A title is at most 500 characters", Vec::new(), None));
                }
                if p.share.as_deref().is_some_and(|share| !matches!(share, "owner" | "members" | "org")) {
                    return Err(CepError::invalid_params("`share` is owner, members or org", Vec::new(), None));
                }
                if p.kind.as_deref().is_some_and(|kind| !matches!(kind, "chat" | "run")) {
                    return Err(CepError::invalid_params("`kind` is chat or run (an agent's session is made by agents.set)", Vec::new(), None));
                }
                tokio::task::spawn_blocking(move || {
                    directory::ensure_user(&user).map_err(store_error)?;
                    p.project_id.as_deref().map_or(Ok(()), |project| check_project(&user, project))?;
                    let org = match p.org_id {
                        Some(org) if directory::orgs_of(&user).map_err(store_error)?.iter().any(|o| o.id == org) => org,
                        Some(org) => return Err(CepError::invalid_params(format!("Not a member of organisation '{org}'"), Vec::new(), None)),
                        None => cluaiz_agents::workspace::org_for_new(&user, p.project_id.as_deref()).map_err(store_error)?,
                    };
                    let members = p.members.unwrap_or_default();
                    check_members(&members)?;
                    if p.assistant && (!members.is_empty() || p.share.as_deref().is_some_and(|share| share != "owner")) {
                        return Err(CepError::invalid_params("A chat with the Assistant is not shared", Vec::new(), None));
                    }
                    let share = match p.assistant {
                        true => None,
                        false => p.share.or(directory::org(&org).map_err(store_error)?.and_then(|o| o.settings.default_share)),
                    };
                    let team = share.as_deref() == Some("members") && members.iter().any(|member| directory::is_team(member));
                    let made = cluaiz_agents::memory::MadeIn { org: Some(&org), project: p.project_id.is_some(), team, assistant: p.assistant };
                    let session = cluaiz_agents::memory::new_session_id_in(made);
                    if let Some(project) = &p.project_id {
                        cluaiz_agents::memory::backends::config::set_route(&session, Some(project.as_str())).map_err(store_error)?;
                    }
                    let change = HeaderChange {
                        title: p.title.map(Some),
                        project_id: p.project_id.map(Some),
                        owner: Some(Some(user)),
                        org_id: Some(Some(org)),
                        share: Some(share),
                        members: (!members.is_empty()).then_some(members),
                        kind: Some(Some(p.kind.unwrap_or_else(|| "chat".into()))),
                        ..Default::default()
                    };
                    let header = store(&session).set_header(&session, change).map_err(store_error)?;
                    Ok(header_json(&header))
                })
                .await
                .map_err(|_| CepError::internal("sessions.create"))?
            },
        )
        .add(
            "sessions.set_header",
            Meta::new(Scope::Write, "Creates or changes a session's header (title, project, the app's own fields)")
                .idempotent(true)
                .error(-32602, "invalid_params", "`project_id` or the title is empty or too long")
                .error(-32004, "project_not_found", "No project with this id: the caller may not open the one that has it")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "title": "Quarterly report", "project_id": "office-report" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "last_seq": 12 })),
            |_: CallCtx, call: Call, p: SetHeader| async move {
                gate_write(&call, &p.session_id).await?;
                let user = user_of(&call);
                if let Some(Some(project)) = &p.project_id {
                    if project.is_empty() || project.len() > 128 {
                        return Err(CepError::invalid_params("`project_id` is 1 to 128 characters", Vec::new(), None));
                    }
                }
                if p.title.as_ref().and_then(|t| t.as_ref()).is_some_and(|t| t.len() > 500) {
                    return Err(CepError::invalid_params("A title is at most 500 characters", Vec::new(), None));
                }
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    if let Some(Some(project)) = &p.project_id {
                        // A chat that is in the project already may be sent back as it is
                        if store(&session).header(&session).map_err(store_error)?.is_none_or(|h| h.project_id.as_ref() != Some(project)) {
                            check_project(&user, project)?;
                        }
                    }
                    // The project decides the session's storage rule from now on
                    if let Some(project) = &p.project_id {
                        cluaiz_agents::memory::backends::config::set_route(&session, project.as_deref()).map_err(store_error)?;
                    }
                    let store = store(&session);
                    let current = store.header(&session).map_err(store_error)?;
                    let mut change = HeaderChange { title: p.title, project_id: p.project_id, app: p.app, ..Default::default() };
                    // A session that names no owner yet becomes the caller's, in the caller's
                    // personal organisation
                    if current.as_ref().is_none_or(|h| h.owner.is_none()) {
                        change.owner = Some(Some(user.clone()));
                        let org = directory::working_org(&user).map_err(store_error)?;
                        change.share = Some(directory::org(&org).map_err(store_error)?.and_then(|o| o.settings.default_share));
                        change.org_id = Some(Some(org));
                    }
                    if p.org_id.is_some() || p.share.is_some() || p.members.is_some() {
                        if current.as_ref().is_some_and(|h| !directory::may_manage(h, &user)) {
                            return Err(CepError::forbidden("session_owner"));
                        }
                        if cluaiz_agents::memory::is_assistant_chat(&session) && (p.members.as_ref().is_some_and(|members| !members.is_empty()) || p.share.as_deref().is_some_and(|share| share != "owner")) {
                            return Err(CepError::invalid_params("A chat with the Assistant is not shared", Vec::new(), None));
                        }
                        if let Some(org) = &p.org_id {
                            if !directory::orgs_of(&user).map_err(store_error)?.iter().any(|o| &o.id == org) {
                                return Err(CepError::invalid_params(format!("Not a member of organisation '{org}'"), Vec::new(), None));
                            }
                            change.org_id = Some(Some(org.clone()));
                        }
                        if let Some(share) = &p.share {
                            if !matches!(share.as_str(), "owner" | "members" | "org") {
                                return Err(CepError::invalid_params("`share` is owner, members or org", Vec::new(), None));
                            }
                            change.share = Some(Some(share.clone()));
                        }
                        if let Some(members) = p.members {
                            check_members(&members)?;
                            change.members = Some(members);
                        }
                    }
                    let header = store.set_header(&session, change).map_err(store_error)?;
                    Ok(header_json(&header))
                })
                .await
                .map_err(|_| CepError::internal("sessions.set_header"))?
            },
        )
        .add(
            "sessions.page",
            Meta::new(Scope::Read, "A page of a session's events from the end, oldest first within the page")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "session_id": "c1", "limit": 2 }),
                    json!({ "session_id": "c1", "more": true, "events": [{ "seq": 11, "kind": "message", "role": "user", "text": "Hi" }, { "seq": 12, "kind": "message", "role": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, call: Call, p: PageParams| async move {
                gate(&call, &p.session_id).await?;
                let limit = p.limit.unwrap_or(100).clamp(1, 5000);
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let page = store(&session).read_page(&session, p.before_seq, limit).map_err(store_error)?;
                    Ok(json!({ "session_id": session, "more": page.more, "events": page.events }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.page"))?
            },
        )
        .add(
            "sessions.messages",
            Meta::new(Scope::Read, "The app's messages of a session (newest version of each), oldest first; pages count from the end")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "session_id": "c1", "limit": 50 }),
                    json!({ "session_id": "c1", "total": 2, "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }, { "id": "m2", "sender": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, call: Call, p: Messages| async move {
                gate(&call, &p.session_id).await?;
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&session);
                    let log = store.read_shared(&session).map_err(store_error)?;
                    // A message over 8 KB is a blob reference in the log: read its text back
                    let mut messages = app_messages::view(&crate::handlers::chat::ingest_events::with_blob_texts(store.as_ref(), &session, &log.events));
                    // A background job that works in this session now: its steps and its text so far
                    messages.extend(crate::voice::board::board().live(&session));
                    let total = messages.len();
                    let end = total.saturating_sub(p.offset.unwrap_or(0));
                    let start = p.limit.map_or(0, |l| end.saturating_sub(l));
                    Ok(json!({ "session_id": session, "total": total, "messages": &messages[start..end] }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.messages"))?
            },
        )
        .add(
            "sessions.put_messages",
            Meta::new(Scope::Write, "Saves the app's messages of a session: new and changed ones become new events; nothing is rewritten")
                .idempotent(true)
                .error(-32602, "invalid_params", "A message has no string `id`, or an id is sent twice")
                .error(-32004, "session_not_found", "No session with this id: make one with sessions.create")
                .error(-32006, "too_large", "More than 100 000 messages")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }], "write_id": "w_81f2" }), json!({ "session_id": "c1", "written": 1, "total": 1 })),
            |_: CallCtx, call: Call, p: PutMessages| async move {
                gate_write(&call, &p.session_id).await?;
                let user = user_of(&call);
                if p.messages.len() > MAX_MESSAGES {
                    return Err(CepError::too_large(MAX_MESSAGES as u64, p.messages.len() as u64));
                }
                if let Some(id) = &p.write_id {
                    if !cluaiz_agents::memory::events::valid_client_id(id) || id.len() > 100 {
                        return Err(CepError::invalid_params("`write_id` is 1 to 100 visible characters without spaces", Vec::new(), None));
                    }
                }
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    use cluaiz_agents::memory::app_index::{self, AppIndex};
                    let store = store(&session);
                    // The App message index finds the changes without reading the log, when it covers
                    // the session's last seq or the newer events can be read after it
                    let saved = app_index::load(&session).filter(|index| !index.native);
                    let indexed = match (saved.clone(), store.last_seq(&session)) {
                        (Some(index), Ok(seq)) => app_index::catch_up(&*store, &session, index, seq),
                        _ => None,
                    };
                    let (changes, base) = match indexed {
                        Some(index) => (index.changes(&p.messages, p.replace), Some(index)),
                        None => match store.read_shared(&session) {
                            Ok(log) => (app_messages::changes_for_log(&crate::handlers::chat::ingest_events::with_blob_texts(store.as_ref(), &session, &log.events), &p.messages, p.replace), Some(AppIndex::build(&log.events))),
                            // A remote primary that is down cannot be read: the changes against the last
                            // index are queued (the outbox); without an index the messages are queued as
                            // sent, and deletions wait for the next save that can read the session
                            Err(e) => match saved {
                                Some(index) => {
                                    tracing::warn!("⚠️ [Memory] Session {} not readable now ({:#}); queuing the changes against its last index", session, e);
                                    (index.changes(&p.messages, p.replace), Some(index))
                                }
                                None => {
                                    tracing::warn!("⚠️ [Memory] Session {} not readable now ({:#}); saving the messages as sent", session, e);
                                    (app_messages::changes(&[], &p.messages, false), None)
                                }
                            },
                        },
                    };
                    let changes = changes.map_err(|e| CepError::invalid_params(e, Vec::new(), None))?;
                    let changes = app_messages::with_authors(changes, &user, "");
                    let events: Vec<NewEvent> = match &p.write_id {
                        Some(write) => changes.into_iter().enumerate().map(|(i, e)| e.with_id(format!("{write}:{i}"))).collect(),
                        None => changes,
                    };
                    let appended = store.append(&session, events).map_err(store_error)?;
                    let written = appended.len();
                    store.sync(&session).map_err(store_error)?;
                    claim(&*store, &session, &user)?;
                    let total = base.and_then(|mut index| {
                        index.apply(&appended);
                        app_index::save(&session, &index);
                        (!index.native).then(|| index.total())
                    });
                    let total = total.or_else(|| store.read_shared(&session).ok().map(|log| app_messages::view(&crate::handlers::chat::ingest_events::with_blob_texts(store.as_ref(), &session, &log.events)).len()));
                    Ok(json!({ "session_id": session, "written": written, "total": total }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.put_messages"))?
            },
        )
        .add(
            "sessions.put_blob",
            Meta::new(Scope::Write, "Stores bytes for a session (an attachment) by content; the same bytes are stored once")
                .idempotent(true)
                .error(-32602, "invalid_params", "`base64` is not valid base64")
                .error(-32006, "too_large", "More than 64 MiB")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "base64": "aGVsbG8=" }), json!({ "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", "size": 5 })),
            |_: CallCtx, call: Call, p: PutBlob| async move {
                gate_write(&call, &p.session_id).await?;
                use base64::Engine as _;
                if p.base64.len() / 4 * 3 > MAX_BLOB + 3 {
                    return Err(CepError::too_large(MAX_BLOB as u64, (p.base64.len() / 4 * 3) as u64));
                }
                let bytes = base64::engine::general_purpose::STANDARD.decode(p.base64.trim()).map_err(|e| CepError::invalid_params(format!("`base64`: {e}"), Vec::new(), None))?;
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let reference = store(&session).put_blob(&session, &bytes).map_err(store_error)?;
                    Ok(json!({ "ref": reference, "size": bytes.len() }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.put_blob"))?
            },
        )
        .add(
            "sessions.get_blob",
            Meta::new(Scope::Read, "Bytes stored for a session, by reference")
                .error(-32004, "blob_not_found", "No blob with this reference in the session's store")
                .example(json!({ "session_id": "c1", "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824" }), json!({ "ref": "sha256:2cf2…", "size": 5, "base64": "aGVsbG8=" })),
            |_: CallCtx, call: Call, p: GetBlob| async move {
                gate(&call, &p.session_id).await?;
                use base64::Engine as _;
                let session = p.session_id;
                let reference = p.reference;
                tokio::task::spawn_blocking(move || {
                    // Not a blob: a file of `sessions.files` whose content is inside its message
                    let bytes = match store(&session).get_blob(&session, &reference) {
                        Ok(bytes) => Some(bytes),
                        Err(_) => cluaiz_agents::memory::file_index::content(&session, &reference).map_err(store_error)?,
                    };
                    let bytes = bytes.ok_or_else(|| CepError::not_found("blob_not_found", format!("No blob {reference}")))?;
                    Ok(json!({ "ref": reference, "size": bytes.len(), "base64": base64::engine::general_purpose::STANDARD.encode(&bytes) }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.get_blob"))?
            },
        );
}
