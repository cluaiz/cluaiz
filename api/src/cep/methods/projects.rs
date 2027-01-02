//! `projects.*`: the projects of Personal and of the organisations (`cluaiz_agents::workspace::projects`).
//! Work, the IDE and chats share them by id: the IDE's "Open Folder" links a folder as a project,
//! Work shows it, and a chat request names it with `project_id`. A caller sees the projects it has a role
//! in (`Project::role`); any other does not exist for it. The groups of the Work page are per person: those
//! of the machine's own user in `<CLUAIZ_HOME>/config/work_groups.json`, others in their user's folder.

use super::sessions::user_of;
use crate::cep::{roots, CallCtx};
use cluaiz_agents::memory::{directory, lock, unreadable};
use cluaiz_agents::workspace::homes;
use cluaiz_agents::workspace::projects::{Change, Found, Projects};
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    /// The project's name; its folder is named after its id
    name: String,
    /// The app's own fields (icon, cover, theme, favorite, groups)
    #[serde(default)]
    app: Option<Value>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Link {
    /// An absolute folder path; the project that already has it is returned
    path: String,
    /// Name (default: the folder's name)
    #[serde(default)]
    name: Option<String>,
    /// The app's own fields (icon, cover, theme, favorite, groups), for a new project
    #[serde(default)]
    app: Option<Value>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    /// The project's id
    id: String,
    /// The revision the caller read; a change to a newer project is refused
    revision: u64,
    /// New name; its folder stays
    #[serde(default)]
    name: Option<String>,
    /// The app's own fields, replaced whole; null clears them; leave out to keep them
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<Value>")]
    app: Option<Option<Value>>,
    /// Who may open it besides its owner and the admins of its organisation: `owner` (nobody, the
    /// default), `members` (those in `members`) or `org` (everybody in the organisation)
    #[serde(default)]
    share: Option<String>,
    /// The user ids it is opened to with `members`, replaced whole; only users of its organisation. A team gets it with `orgs.update_team`
    #[serde(default)]
    members: Option<Vec<String>>,
}

fn some<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Id {
    /// The project's id
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Groups {
    /// The Work page's groups as the app keeps them (names, order, colours)
    #[schemars(with = "Value")]
    groups: Value,
}

fn project_json(found: &Found) -> Value {
    let mut value = serde_json::to_value(found).unwrap_or(Value::Null);
    value["folder"] = json!(roots::display(&found.folder));
    value["work_dir"] = json!(roots::display(&found.work_dir));
    // The teams that work on it; what cannot be read is said by the calls of the organisation
    value["teams"] = json!(found.project.teams().unwrap_or_default());
    value["share"] = json!(found.project.share.as_deref().unwrap_or("owner"));
    value
}

fn failure(e: anyhow::Error) -> CepError {
    let text = format!("{e:#}");
    if text.starts_with("project_not_found") {
        CepError::not_found("project_not_found", "No project with this id")
    } else if text.starts_with("stale") {
        CepError::conflict("stale_revision", text)
    } else {
        CepError::invalid_params(text, Vec::new(), None)
    }
}

/// The project and the caller's role in it; without a role there is none
fn open(id: &str, caller: &str) -> Result<(Found, String), CepError> {
    let missing = || CepError::not_found("project_not_found", "No project with this id");
    let found = Projects::shared().get(id).map_err(failure)?.ok_or_else(missing)?;
    let role = found.project.role_behind_lock(caller).map_err(failure)?.ok_or_else(missing)?;
    if let Some(bar) = lock::of_project(&found.project, caller) { return Err(super::lock::closed(&bar, caller)); }
    lock::used_project(&found.project, caller);
    Ok((found, role))
}

/// A project with a lock of its own that is closed now: that it is there and who locked it, not what it is
fn locked_json(found: &Found, user: &str) -> anyhow::Result<Option<Value>> {
    let project = &found.project;
    let Some(bar) = lock::of_project(project, user).filter(|bar| matches!(bar.thing, lock::Thing::Project(_))) else { return Ok(None) };
    if lock::of_org(&project.org(), user).is_some() || project.role_behind_lock(user)?.is_none() { return Ok(None); }
    Ok(Some(json!({ "id": project.id, "name": "Locked project", "kind": project.kind, "created": project.created, "updated": project.updated, "org_id": project.org(),
        "owner": project.owner(), "revision": project.revision, "locked": true, "locked_by": bar.by })))
}

fn groups_path(user: &str) -> std::path::PathBuf {
    let folder = if user == directory::LOCAL_USER { cluaiz_core::EnvironmentManager::current().global_dir.join("config") } else { directory::user_dir(user) };
    folder.join("work_groups.json")
}

const GROUPS: &str = "project_groups";

/// An error: they are there and cannot be read (`unreadable` names them)
fn saved_groups(user: &str) -> anyhow::Result<Option<Value>> {
    unreadable::file(GROUPS, user, &groups_path(user))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, CepError> + Send + 'static) -> Result<T, CepError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| CepError::internal("projects"))?
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "projects.list",
            Meta::new(Scope::Read, "The caller's projects and those opened to them, newest change first. One that is locked now has no name or folder but `locked` and `locked_by` (`lock.open`). `homes`: the folders with agent files of their organisations, of the teams they are in and their own there; each is named like a project by its id, and `role` says what the caller may do in it").example(
                json!({}),
                json!({ "projects": [{ "id": "prj_9d41f0a7c3be2586", "name": "Office report", "kind": "dedicated", "folder": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586", "work_dir": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586", "revision": 1 }] }),
            ),
            |_: CallCtx, call: Call, _: NoParams| async move {
                let user = user_of(&call);
                blocking(move || {
                    let mut projects = Vec::new();
                    for found in Projects::shared().list().map_err(failure)? {
                        if found.project.role(&user).map_err(failure)?.is_some() {
                            projects.push(project_json(&found));
                        } else if let Some(locked) = locked_json(&found, &user).map_err(failure)? {
                            projects.push(locked);
                        }
                    }
                    let homes: Vec<Value> = homes::of_user(&user).map_err(failure)?.into_iter().map(|(found, role)| {
                        let mut home = project_json(&found);
                        home["role"] = json!(role);
                        home
                    }).collect();
                    Ok(json!({ "projects": projects, "homes": homes, "root": roots::display(&Projects::default_root()) }))
                })
                .await
            },
        )
        .add(
            "projects.get",
            Meta::new(Scope::Read, "One project by id")
                .error(-32004, "project_not_found", "No project with this id")
                .example(json!({ "id": "prj_9d41f0a7c3be2586" }), json!({ "id": "prj_9d41f0a7c3be2586", "name": "Office report", "kind": "dedicated", "revision": 1 })),
            |_: CallCtx, call: Call, p: Id| async move {
                let user = user_of(&call);
                blocking(move || open(&p.id, &user).map(|(found, _)| project_json(&found))).await
            },
        )
        .add(
            "projects.create",
            Meta::new(Scope::Write, "Creates a project with its own folder: in the workspace, or in the organisation the caller works in")
                .error(-32602, "invalid_params", "The name is empty or too long")
                .example(json!({ "name": "Office report" }), json!({ "id": "prj_9d41f0a7c3be2586", "name": "Office report", "kind": "dedicated", "revision": 1 })),
            |_: CallCtx, call: Call, p: Create| async move {
                let user = user_of(&call);
                let root = Projects::default_root();
                call.check_path(&root)?;
                blocking(move || Projects::shared().create(&user, &p.name, p.app).map(|f| project_json(&f)).map_err(failure)).await
            },
        )
        .add(
            "projects.link",
            Meta::new(Scope::Write, "A folder as a project: the project that already has it, else a new linked project")
                .idempotent(true)
                .error(-32602, "invalid_params", "Not an absolute path to a folder, or this folder cannot be used")
                .error(-32002, "forbidden", "The folder is outside the caller's roots (`data.needs: \"roots\"`)")
                .example(json!({ "path": "C:/Users/me/Downloads" }), json!({ "created": true, "project": { "id": "prj_27c8b3e6a0f15d94", "kind": "linked", "path": "C:/Users/me/Downloads" } })),
            |_: CallCtx, call: Call, p: Link| async move {
                let path = std::path::PathBuf::from(&p.path);
                if !path.is_absolute() {
                    return Err(roots::invalid("path", "The folder path must be absolute"));
                }
                // Where the folder is, not how it was written: a link may lead into the Cluaiz home
                let at = roots::resolve(&p.path, &path, true)?;
                call.check_tree(&at)?;
                call.check_write(&at)?;
                let user = user_of(&call);
                blocking(move || {
                    let (found, created) = Projects::shared().link(&user, &path, p.name.as_deref(), p.app).map_err(failure)?;
                    Ok(json!({ "created": created, "project": project_json(&found) }))
                })
                .await
            },
        )
        .add(
            "projects.update",
            Meta::new(Scope::Write, "Renames a project, changes the app's fields or who may open it; names the revision it read")
                .error(-32004, "project_not_found", "No project with this id")
                .error(-32005, "stale_revision", "The project changed since it was read")
                .error(-32002, "forbidden", "The caller only reads the project (`data.needs: \"write\"`), or is neither its owner nor an admin and names `share` or `members` (`org_admin`)")
                .example(json!({ "id": "prj_9d41f0a7c3be2586", "revision": 1, "name": "Yearly report" }), json!({ "id": "prj_9d41f0a7c3be2586", "name": "Yearly report", "revision": 2 })),
            |_: CallCtx, call: Call, p: Update| async move {
                let user = user_of(&call);
                blocking(move || {
                    let role = open(&p.id, &user)?.1;
                    if role == "viewer" {
                        return Err(CepError::forbidden("write"));
                    }
                    if (p.share.is_some() || p.members.is_some()) && !matches!(role.as_str(), "owner" | "admin") {
                        return Err(CepError::forbidden("org_admin"));
                    }
                    let change = Change { name: p.name, app: p.app, share: p.share, members: p.members };
                    Projects::shared().change(&p.id, p.revision, change).map(|f| project_json(&f)).map_err(failure)
                })
                .await
            },
        )
        .add(
            "projects.open",
            Meta::new(Scope::Write, "Records that a project was opened (the IDE's recent folders) and returns it")
                .error(-32004, "project_not_found", "No project with this id")
                .example(json!({ "id": "prj_27c8b3e6a0f15d94" }), json!({ "id": "prj_27c8b3e6a0f15d94", "opened": "2026-12-03T10:00:00.000Z" })),
            |_: CallCtx, call: Call, p: Id| async move {
                let user = user_of(&call);
                blocking(move || {
                    open(&p.id, &user)?;
                    Projects::shared().touch(&p.id).map(|f| project_json(&f)).map_err(failure)
                })
                .await
            },
        )
        .add(
            "projects.unlink",
            Meta::new(Scope::Write, "Takes a project out of the list; no file is deleted (its project.json is renamed)")
                .error(-32004, "project_not_found", "No project with this id")
                .error(-32002, "forbidden", "The caller is neither its owner nor an admin of its organisation (`data.needs: \"org_admin\"`)")
                .example(json!({ "id": "prj_27c8b3e6a0f15d94" }), json!({ "id": "prj_27c8b3e6a0f15d94", "removed": true, "files_kept": true })),
            |_: CallCtx, call: Call, p: Id| async move {
                let user = user_of(&call);
                blocking(move || {
                    if !matches!(open(&p.id, &user)?.1.as_str(), "owner" | "admin") {
                        return Err(CepError::forbidden("org_admin"));
                    }
                    Projects::shared().remove(&p.id).map_err(failure)?;
                    lock::forget(&lock::Thing::Project(p.id.clone()));
                    Ok(json!({ "id": p.id, "removed": true, "files_kept": true }))
                })
                .await
            },
        )
        .add(
            "projects.groups",
            Meta::new(Scope::Read, "The caller's groups of the Work page").example(json!({}), json!({ "groups": [{ "id": "g1", "name": "Office" }] })),
            |_: CallCtx, call: Call, _: NoParams| async move {
                Ok(json!({ "groups": saved_groups(&user_of(&call)).ok().flatten().unwrap_or(json!([])) }))
            },
        )
        .add(
            "projects.set_groups",
            Meta::new(Scope::Write, "Saves the caller's groups of the Work page (the whole list)")
                .idempotent(true)
                .error(-32006, "too_large", "More than 1 MiB")
                .example(json!({ "groups": [{ "id": "g1", "name": "Office" }] }), json!({ "saved": true })),
            |_: CallCtx, call: Call, p: Groups| async move {
                let bytes = serde_json::to_vec_pretty(&p.groups).map_err(|_| CepError::internal("projects.set_groups"))?;
                if bytes.len() > 1024 * 1024 {
                    return Err(CepError::too_large(1024 * 1024, bytes.len() as u64));
                }
                let user = user_of(&call);
                directory::ensure_user(&user).map_err(failure)?;
                let path = groups_path(&user);
                let write = || -> std::io::Result<()> {
                    std::fs::create_dir_all(path.parent().unwrap_or(&path))?;
                    if saved_groups(&user).is_err() {
                        std::fs::copy(&path, path.with_extension("json.broken"))?;
                    }
                    let temp = path.with_extension(format!("json.{}.part", std::process::id()));
                    std::fs::write(&temp, &bytes)?;
                    std::fs::rename(&temp, &path)?;
                    unreadable::forget(GROUPS, &user);
                    Ok(())
                };
                write().map_err(|e| roots::io_error("save work groups", e))?;
                Ok(json!({ "saved": true }))
            },
        );
}
