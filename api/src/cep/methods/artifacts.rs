//! `artifacts.*`: what the AI made, kept as files of the Engine (`cluaiz_agents::workspace::artifacts`).
//! The content is stored and given back; nothing here opens, runs or renders it.

use super::sessions::{gate_write, user_of};
use crate::cep::{roots, CallCtx};
use base64::prelude::*;
use cluaiz_agents::memory::{directory, store_for};
use cluaiz_agents::workspace::artifacts::{self, Change, Error, Filter, Item, Kind, New, Saved, Viewer};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

const PAGE: usize = 50;
const MAX_PAGE: usize = 500;
/// How often Trash is looked at for items over their days
const TRASH_CHECK: std::time::Duration = std::time::Duration::from_secs(60 * 60);
const EVENTS: &str = "artifact.";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Save {
    /// The chat that made it. A chat the Engine does not keep (a temporary one) is refused
    session_id: String,
    /// The client's own text for the message and the place in it, at most 200 bytes. The same key and
    /// content again change nothing
    key: String,
    /// Shown on the card; cut at 200 characters
    title: String,
    /// `page`, `drawing`, `document`, `picture`, `table`, `slides` or `file`
    #[serde(rename = "type")]
    kind: String,
    /// `html`, `svg`, `md`, `png`: 1 to 10 letters and digits
    extension: String,
    /// The content as text (send this or `data_base64`)
    #[serde(default)]
    text: Option<String>,
    /// The content as standard base64 (send this or `text`)
    #[serde(default)]
    data_base64: Option<String>,
    /// The message it is in
    #[serde(default)]
    message_id: Option<String>,
    /// The item the user had open: the content becomes a version of it
    #[serde(default)]
    id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    /// Only this project
    #[serde(default)]
    project_id: Option<String>,
    /// Only items without a project that the caller may open
    #[serde(default)]
    personal: bool,
    /// Only this type: `page`, `drawing`, `document`, `picture`, `table`, `slides` or `file`
    #[serde(rename = "type", default)]
    kind: Option<String>,
    /// Only starred (true) or only not starred (false) ones
    #[serde(default)]
    starred: Option<bool>,
    /// Only pinned (true) or only not pinned (false) ones
    #[serde(default)]
    pinned: Option<bool>,
    /// What is in Trash instead of what is not
    #[serde(default)]
    trash: bool,
    /// Part of the title, in any case
    #[serde(default)]
    query: Option<String>,
    /// Most items (default 50, at most 500)
    #[serde(default)]
    limit: Option<usize>,
    /// `next` of the page before
    #[serde(default)]
    after: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Get {
    /// The item's id
    id: String,
    /// A version's number (default: the newest)
    #[serde(default)]
    version: Option<u32>,
    /// Also the content (default true)
    #[serde(default)]
    content: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    /// The item's id
    id: String,
    /// A new title; the file on disk keeps its name
    #[serde(default)]
    title: Option<String>,
    /// Star or unstar it for the caller
    #[serde(default)]
    starred: Option<bool>,
    /// Pin or unpin it for the caller
    #[serde(default)]
    pinned: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Delete {
    /// The item's id
    id: String,
    /// Remove an item that is in Trash for good
    #[serde(default)]
    forever: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Restore {
    /// The item's id
    id: String,
    /// Make this version's content the newest version
    #[serde(default)]
    version: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Separate {
    /// The item's id
    id: String,
    /// The version that becomes an item of its own
    version: u32,
}

fn failure(error: Error) -> CepError {
    match error {
        Error::NotFound => CepError::not_found("artifact_not_found", "No artifact or version with this id"),
        Error::Deleted => CepError::not_found("artifact_deleted", "This save was in an item that was deleted; new content is saved as a new item"),
        Error::Invalid(field) => roots::invalid(field, &format!("`{field}` is not valid here")),
        Error::TooLarge { limit, size } => CepError::too_large(limit, size),
        Error::FileMissing => CepError::not_found("artifact_file_missing", "The item is in the list, but its file was removed from its folder"),
        Error::Io(error) => roots::io_error("artifacts", error),
        Error::Store(error) => CepError::unavailable("projects_unavailable", format!("{error:#}")),
    }
}

/// `work` for the caller, whose access is asked for once in an answer
async fn blocking<T: Send + 'static>(call: &Call, work: impl FnOnce(&Viewer) -> Result<T, Error> + Send + 'static) -> Result<T, CepError> {
    let user = user_of(call);
    tokio::task::spawn_blocking(move || work(&Viewer::new(&user))).await.map_err(|_| CepError::internal("artifacts"))?.map_err(failure)
}

fn kind(name: &str) -> Result<Kind, CepError> {
    Kind::parse(name).ok_or_else(|| roots::invalid("type", "`type` is page, drawing, document, picture, table, slides or file"))
}

/// Only for `system.events`, which gives it to callers who may see the item (`may_see_event`)
fn tell(name: &str, item: &Item, viewer: &Viewer) {
    let project = viewer.show(item).ok().and_then(|shown| shown.project_id);
    cluaiz_cep::events::note(&format!("{EVENTS}{name}"), json!({ "id": item.id(), "project_id": project, "user": item.owner() }));
}

/// An event of an artifact is only for who may see the artifact, one of an automation for who may open
/// its project; every other event is for all
pub(super) fn may_see_event(name: &str, data: &Value, user: &str) -> bool {
    if name.starts_with("automation.") {
        let project = data["project"].as_str().or(data["from"]["project"].as_str()).unwrap_or_default();
        let id = cluaiz_agents::workspace::project_id(std::path::Path::new(project));
        return id.is_ok_and(|id| cluaiz_agents::workspace::project_role(user, &id).is_ok_and(|role| role.is_some()));
    }
    !name.starts_with(EVENTS) || artifacts::may_see(user, data["user"].as_str().unwrap_or(directory::LOCAL_USER))
}

/// Removes what was in Trash longer than `artifacts.trash_days`; runs at start and every hour
pub async fn trash_job() {
    let mut tick = tokio::time::interval(TRASH_CHECK);
    loop {
        tick.tick().await;
        match tokio::task::spawn_blocking(|| artifacts::empty_trash(chrono::Utc::now())).await {
            Ok(Ok(removed)) => removed.iter().for_each(|item| tell("deleted", item, &Viewer::new(item.owner()))),
            Ok(Err(error)) => tracing::warn!("Trash of the artifacts was not looked at: {error:?}"),
            Err(_) => tracing::warn!("Trash of the artifacts was not looked at"),
        }
    }
}

fn example() -> Value {
    json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10", "title": "Quarterly report", "type": "document", "extension": "md", "size": 8120, "version": 2,
        "project_id": "office-report-a1b2c3", "session_id": "s_20261225_101500_k3p9", "message_id": "m7", "created": "2026-12-25T10:15:02.000Z",
        "updated": "2026-12-25T10:21:40.000Z", "starred": false, "pinned": false, "deleted": null })
}

/// The errors of every method that writes
fn writes(meta: Meta) -> Meta {
    meta.error(-32002, "forbidden", "The OS refused access (`os_permission_denied`): another program holds the file, or the folder is not writable")
        .error(-32010, "filesystem_error", "The disk is full or could not be written; the item is as before")
}

/// The errors of every method that changes the item of an id
fn changes(meta: Meta) -> Meta {
    writes(meta.error(-32004, "artifact_not_found", "No item or version with this id that the caller may see"))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "artifacts.save",
            writes(Meta::new(Scope::Write, "Saves something a chat made as an item of the caller: once per key and content, else as a new version or a new item"))
                .idempotent(true)
                .error(-32004, "session_not_found", "The Engine does not keep this chat (a temporary chat), or the caller may not open it")
                .error(-32004, "artifact_deleted", "The same key and content were in an item that was deleted since: a window that saves late brings nothing back")
                .error(-32602, "invalid_params", "Both or neither of `text` / `data_base64`, or a field that is not valid")
                .error(-32006, "too_large", "Larger than the setting `artifacts.max_file_mb`")
                .example(
                    json!({ "session_id": "s_20261225_101500_k3p9", "key": "m7:0", "message_id": "m7", "title": "Quarterly report", "type": "document", "extension": "md", "text": "# Quarterly report\n" }),
                    json!({ "saved": "version", "artifact": example() }),
                ),
            |_: CallCtx, call: Call, p: Save| async move {
                gate_write(&call, &p.session_id).await?;
                let kind = kind(&p.kind)?;
                let bytes = match (p.text, p.data_base64) {
                    (Some(text), None) => text.into_bytes(),
                    (None, Some(data)) => BASE64_STANDARD.decode(data).map_err(|_| roots::invalid("data_base64", "Invalid base64 data"))?,
                    _ => return Err(roots::invalid("text", "Provide exactly one of text or data_base64")),
                };
                blocking(&call, move |viewer| {
                    let header = store_for(&p.session_id).header(&p.session_id)?.unwrap_or_default();
                    let new = New { session_id: p.session_id, org: directory::org_of(&header), project: header.project_id, message_id: p.message_id, key: p.key, id: p.id, title: p.title, kind, extension: p.extension, bytes };
                    let (saved, item) = artifacts::save(viewer, new)?;
                    if saved != Saved::Same {
                        tell("saved", &item, viewer);
                    }
                    let saved = match saved {
                        Saved::New => "new",
                        Saved::Version => "version",
                        Saved::Same => "same",
                    };
                    Ok(json!({ "saved": saved, "artifact": viewer.show(&item)? }))
                })
                .await
            },
        )
        .add(
            "artifacts.list",
            Meta::new(Scope::Read, "The items the caller may see, newest content first, in pages")
                .error(-32602, "invalid_params", "`type` is not a known one")
                .example(json!({ "type": "document", "limit": 1 }), json!({ "artifacts": [example()], "total": 12, "next": "2026-12-25T10:21:40.000Z|a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10" })),
            |_: CallCtx, call: Call, p: List| async move {
                let filter = Filter {
                    project: p.project_id,
                    personal: p.personal,
                    kind: p.kind.as_deref().map(kind).transpose()?,
                    starred: p.starred,
                    pinned: p.pinned,
                    trash: p.trash,
                    query: p.query,
                    limit: p.limit.unwrap_or(PAGE).clamp(1, MAX_PAGE),
                    after: p.after,
                };
                blocking(&call, move |viewer| {
                    let page = artifacts::list(viewer, &filter)?;
                    let items = page.items.iter().map(|item| viewer.show(item)).collect::<Result<Vec<_>, _>>()?;
                    Ok(json!({ "artifacts": items, "total": page.total, "next": page.next }))
                })
                .await
            },
        )
        .add(
            "artifacts.get",
            Meta::new(Scope::Read, "One item with its versions and its content; the owner on this machine also gets the path of the file")
                .error(-32004, "artifact_not_found", "No item or version with this id that the caller may see")
                .error(-32004, "artifact_file_missing", "The file was removed from its folder by hand")
                .example(
                    json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10", "version": 1 }),
                    json!({ "artifact": example(), "versions": [{ "number": 1, "created": "2026-12-25T10:15:02.000Z", "size": 19, "extension": "md", "session_id": "s_20261225_101500_k3p9", "message_id": "m3", "made_by": "u_owner" }],
                        "path": "C:/Users/me/.cluaiz/workspace/.artifact/a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10/versions/1.md", "text": "# Quarterly report\n" }),
                ),
            |ctx: CallCtx, call: Call, p: Get| async move {
                let host = call.principal.owner && !ctx.remote;
                blocking(&call, move |viewer| {
                    let item = viewer.get(&p.id)?;
                    let version = |v: &artifacts::Version| {
                        let (session_id, message_id) = viewer.origin(v);
                        json!({ "number": v.number, "created": v.created, "size": v.size, "extension": v.extension, "session_id": session_id, "message_id": message_id, "made_by": v.made_by })
                    };
                    let versions: Vec<_> = item.versions().iter().map(version).collect();
                    let mut answer = json!({ "artifact": viewer.show(&item)?, "versions": versions });
                    if host {
                        answer["path"] = json!(roots::display(&item.path(p.version)?));
                    }
                    if p.content.unwrap_or(true) {
                        match String::from_utf8(item.read(p.version)?.1) {
                            Ok(text) => answer["text"] = json!(text),
                            Err(data) => answer["data_base64"] = json!(BASE64_STANDARD.encode(data.into_bytes())),
                        }
                    }
                    Ok(answer)
                })
                .await
            },
        )
        .add(
            "artifacts.update",
            changes(Meta::new(Scope::Write, "Renames an item, or sets the caller's own star or pin on it"))
                .idempotent(true)
                .example(json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10", "title": "Quarterly report", "starred": false }), example()),
            |_: CallCtx, call: Call, p: Update| async move {
                blocking(&call, move |viewer| {
                    let item = artifacts::update(viewer, &p.id, Change { title: p.title, starred: p.starred, pinned: p.pinned })?;
                    tell("changed", &item, viewer);
                    Ok(json!(viewer.show(&item)?))
                })
                .await
            },
        )
        .add(
            "artifacts.delete",
            changes(Meta::new(Scope::Write, "Moves an item to Trash, or removes one that is in Trash for good"))
                .destructive()
                .idempotent(true)
                .error(-32602, "invalid_params", "`forever` for an item that is not in Trash")
                .example(json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10" }), json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10", "deleted": "2026-12-25T11:00:00.000Z" })),
            |_: CallCtx, call: Call, p: Delete| async move {
                blocking(&call, move |viewer| {
                    let item = artifacts::delete(viewer, &p.id, p.forever)?;
                    tell("deleted", &item, viewer);
                    Ok(json!({ "id": item.id(), "deleted": viewer.show(&item)?.deleted }))
                })
                .await
            },
        )
        .add(
            "artifacts.restore",
            changes(Meta::new(Scope::Write, "Takes an item out of Trash; with `version`, makes that version's content the newest version"))
                .example(json!({ "id": "a_5f0c2d7e9b1a4c3e8f6d0b2a4c6e8f10" }), example()),
            |_: CallCtx, call: Call, p: Restore| async move {
                blocking(&call, move |viewer| {
                    let item = artifacts::restore(viewer, &p.id, p.version)?;
                    tell("changed", &item, viewer);
                    Ok(json!(viewer.show(&item)?))
                })
                .await
            },
        )
        .add(
            "artifacts.separate",
            changes(Meta::new(Scope::Write, "Makes one version of an item an item of its own; the other versions stay"))
                .error(-32602, "invalid_params", "The item has only one version, or it is in Trash")
                .example(json!({ "id": "a_0d1e", "version": 2 }), json!({ "artifact": example(), "from": example() })),
            |_: CallCtx, call: Call, p: Separate| async move {
                blocking(&call, move |viewer| {
                    let (own, from) = artifacts::separate(viewer, &p.id, p.version)?;
                    tell("saved", &own, viewer);
                    tell("changed", &from, viewer);
                    Ok(json!({ "artifact": viewer.show(&own)?, "from": viewer.show(&from)? }))
                })
                .await
            },
        );
}
