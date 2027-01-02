//! Projects: one folder each, described by `.agents/project.json`: those of Personal in `<CLUAIZ_HOME>/workspace/`,
//! those of an organisation in `<CLUAIZ_HOME>/organisations/<org id>/projects/`.
//! Files remain in the project. With database primary, metadata is also a project record and
//! reads use that record; local files identify this machine's folder without overriding metadata.
//!
//! - A **dedicated** project keeps its files in its folder.
//! - A **linked** project points at a folder elsewhere (`path`). Its own folder holds only its agent files and
//!   the link; the real files stay at the linked path.
//!
//! A folder is named after the id (`prj_9d41f0a7c3be2586`), which never changes: a new name of the project moves
//! nothing, and chats that name a project (`project_id`) keep working. A project made before 0.5.0 keeps the id
//! and the folder it has; a project is found by the id in its file, not by the folder's name.
//! Which teams work on it stands in the teams' own files (`directory_team.rs`), not here.
//! Each project folder has its own `.agents/` (AGENTS.md, rules, skills, memory).
//! Removing a project never deletes the user's files: its `project.json` is renamed to
//! `project.removed.json`, so the project leaves the list and can be added back.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use crate::memory::{backends::records, directory, lock as locks, unreadable};
use cluaiz_core::later::saved;

pub const FILE: &str = "project.json";
const REMOVED: &str = "project.removed.json";
static FOLDERS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn lock() -> std::sync::MutexGuard<'static, ()> { FOLDERS.lock().unwrap_or_else(|error| error.into_inner()) }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// `dedicated` or `linked`
    pub kind: String,
    /// The linked folder (linked projects only)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// RFC 3339, UTC
    pub created: String,
    pub updated: String,
    /// The user it belongs to and the organisation it is in. What lies in a project has neither of
    /// its own: automations, runs, connections and memory ask the project
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
    /// Who else of its organisation may open it, besides its owner and the admins: `members` (those
    /// listed) or `org` (everybody in it). None: nobody
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// The users it is opened to with `members`, besides those of its teams
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// When it was last opened (IDE recent folders)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<String>,
    /// Goes up by one with every change; a change must name the revision it read
    #[serde(default)]
    pub revision: u64,
    /// The app's own fields (icon, cover, theme, favorite, groups), kept as sent
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<Value>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl Project {
    /// The machine's own user when it names none
    pub fn owner(&self) -> &str {
        self.owner.as_deref().unwrap_or(directory::LOCAL_USER)
    }

    /// The owner's Personal when it names none
    pub fn org(&self) -> String {
        self.org_id.clone().unwrap_or_else(|| directory::personal_org(self.owner()))
    }

    /// The role `user` has in it (`directory::role`). Being listed counts only while in the organisation:
    /// who leaves it loses the project at once, without a change to the list. None too while a lock closes it
    pub fn role(&self, user: &str) -> Result<Option<String>> {
        Ok(self.role_behind_lock(user)?.filter(|_| locks::of_project(self, user).is_none()))
    }

    /// The same without the lock: a list shows that something is there
    pub fn role_behind_lock(&self, user: &str) -> Result<Option<String>> {
        if self.kind == super::homes::KIND { return super::homes::role(&self.id, user); }
        let org = self.org();
        if self.owner() != user && self.in_its_teams(&org, user)? {
            return directory::role(&directory::Thing { owner: Some(self.owner()), org, share: Some("org"), members: &[] }, user);
        }
        let listed = self.share.as_deref() == Some("members") && self.owner() != user && directory::listed(&self.members, &org, user)?;
        let share = if listed && !directory::in_org(&org, user)? { None } else { self.share.as_deref() };
        directory::role(&directory::Thing { owner: Some(self.owner()), org, share, members: &self.members }, user)
    }

    fn in_its_teams(&self, org: &str, user: &str) -> Result<bool> {
        if directory::is_personal_org(org) { return Ok(false); }
        match directory::org(org) {
            Err(error) if unreadable::is(&error) => Ok(false),
            found => Ok(found?.is_some_and(|org| org.team_with_project(&self.id, user))),
        }
    }

    /// The teams that work on it, by id
    pub fn teams(&self) -> Result<Vec<String>> {
        let org = self.org();
        if directory::is_personal_org(&org) { return Ok(Vec::new()); }
        Ok(directory::org(&org)?.map(|org| org.teams.into_iter().filter(|team| team.projects.contains(&self.id)).map(|team| team.id).collect()).unwrap_or_default())
    }
}

/// What to change in a project; None keeps it
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub name: Option<String>,
    pub app: Option<Option<Value>>,
    /// `owner`, `members` or `org` (`Project::share`)
    pub share: Option<String>,
    /// The whole list for `members`; a team is given the project in its own record
    pub members: Option<Vec<String>>,
}

/// A project with where it is on disk
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    #[serde(flatten)]
    pub project: Project,
    /// Its folder in the workspace (holds `.agents/`)
    pub folder: PathBuf,
    /// Where its files are: the folder itself, or the linked path
    pub work_dir: PathBuf,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// `Office Report 2026!` → `office-report-2026`; empty → `project`
pub fn kebab(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(60).collect();
    let out = out.trim_matches('-').to_string();
    if out.is_empty() {
        "project".into()
    } else {
        out
    }
}

fn new_id() -> String {
    directory::new_id("prj_")
}

/// The organisation the user has open. A project can be made while the database is away: then it is
/// not known, and the project is in its owner's Personal, where nobody else sees it. Another person
/// than the machine's own has a record first: a project of somebody unknown would be taken for lost
fn open_org(user: &str) -> Result<Option<String>> {
    if user != directory::LOCAL_USER { directory::ensure_user(user)?; }
    Ok(directory::working_org(user).inspect_err(|error| tracing::warn!("A new project goes to Personal, the open organisation cannot be read: {error:#}")).ok())
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty() && name.chars().count() <= 120, "A project name is 1 to 120 characters");
    anyhow::ensure!(!name.chars().any(char::is_control), "A project name has no control characters");
    Ok(name.to_string())
}

/// The projects of a workspace folder and of the organisations beside it
pub struct Projects {
    root: PathBuf,
    /// `<CLUAIZ_HOME>/organisations`; None: only the workspace
    homes: Option<PathBuf>,
}

/// A free folder in `place`: `base`, else `base-2`, `base-3`, …
fn free_folder(place: &Path, base: &str) -> PathBuf {
    let mut n = 1;
    loop {
        let name = if n == 1 { base.to_string() } else { format!("{base}-{n}") };
        let path = place.join(&name);
        // `sources` in the workspace holds the Personal ones
        if !path.exists() && name != super::sources::FOLDER {
            return path;
        }
        n += 1;
    }
}

/// Two paths name the same folder (case and `\\?\` on Windows, symlinks)
fn same_place(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let p = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let text = p.to_string_lossy().trim_start_matches(r"\\?\").trim_end_matches(['/', '\\']).replace('\\', "/");
        if cfg!(windows) {
            text.to_lowercase()
        } else {
            text
        }
    };
    norm(a) == norm(b)
}

impl Projects {
    pub fn new(root: PathBuf) -> Self {
        Self { root, homes: None }
    }

    /// `<CLUAIZ_HOME>/workspace`
    pub fn default_root() -> PathBuf {
        cluaiz_core::EnvironmentManager::current().global_dir.join("workspace")
    }

    pub fn shared() -> Self {
        Self { root: Self::default_root(), homes: Some(directory::homes_root()) }
    }

    /// Where the projects of an organisation are; None or Personal: the workspace
    fn place(&self, org: Option<&str>) -> PathBuf {
        match (&self.homes, org) {
            (Some(homes), Some(org)) if directory::valid_id(org) && !directory::is_personal_org(org) => homes.join(org).join("projects"),
            _ => self.root.clone(),
        }
    }

    /// Every folder that holds projects
    fn places(&self) -> std::io::Result<Vec<PathBuf>> {
        let mut places = vec![self.root.clone()];
        let Some(homes) = &self.homes else { return Ok(places) };
        match std::fs::read_dir(homes) {
            Ok(entries) => for entry in entries { places.push(entry?.path().join("projects")); },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        Ok(places)
    }

    /// The folders in them
    fn folders(&self) -> std::io::Result<Vec<std::fs::DirEntry>> {
        let mut folders = Vec::new();
        for place in self.places()? {
            match std::fs::read_dir(place) {
                Ok(entries) => for entry in entries { folders.push(entry?); },
                Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(folders)
    }

    fn read(folder: &Path) -> Result<Option<Found>> {
        // Its id is in the file, so a file that cannot be read is named by its folder
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let project: Project = match std::fs::read(folder.join(".agents").join(FILE)) {
            Ok(body) => serde_json::from_slice(&body).map_err(|_| unreadable::name("project", &name))?,
            Err(error) if matches!(error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory) => return Ok(None),
            Err(_) => return Err(unreadable::name("project", &name)),
        };
        // With a database this file is a copy: that it can be read says nothing about the record
        if records::files_primary("project", &project.id).unwrap_or(false) { unreadable::forget("project", &name); }
        let work_dir = match (&project.kind[..], &project.path) {
            ("linked", Some(path)) => PathBuf::from(path),
            _ => folder.to_path_buf(),
        };
        Ok(Some(Found { project, folder: folder.to_path_buf(), work_dir }))
    }

    fn write(folder: &Path, project: &Project) -> Result<()> {
        let body = saved(|| serde_json::to_string(project))?;
        records::put_native("project", &project.id, &project.org(), &body)?;
        Self::write_file(folder, project)
    }

    fn write_file(folder: &Path, project: &Project) -> Result<()> {
        Self::write_native_file(folder, &saved(|| serde_json::to_string_pretty(project))?)
    }

    fn write_native_file(folder: &Path, body: &str) -> Result<()> {
        let dir = folder.join(".agents");
        std::fs::create_dir_all(&dir)?;
        Ok(crate::memory::write_whole(&dir.join(FILE), body.as_bytes())?)
    }

    /// Every project, newest change first
    pub(super) fn local(&self) -> Vec<Found> {
        let mut found: Vec<Found> = self.folders()
            .unwrap_or_else(|error| { tracing::warn!("[Projects] A folder of projects cannot be read: {error}"); Vec::new() })
            .into_iter()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| Self::read(&e.path()).ok().flatten())
            .collect();
        found.sort_by(|a, b| b.project.updated.cmp(&a.project.updated));
        found
    }

    fn stored(&self, id: &str, body: &str) -> Result<Found> {
        let project: Project = unreadable::parse("project", id, body.as_bytes())?;
        Self::validate_record(id, &project)?;
        let local = self.local().into_iter().find(|f| f.project.id == id).map(|f| f.folder);
        let folder = local.clone().unwrap_or_else(|| free_folder(&self.place(Some(&project.org())), id));
        let work_dir = if project.kind == "linked" { PathBuf::from(project.path.as_ref().context("Linked project path")?) } else { folder.clone() };
        anyhow::ensure!(work_dir.is_absolute(), "Invalid stored project path");
        if local.is_none() {
            // Its folder may be here with a file that cannot be read; a second folder would hide the first one's files
            for name in [id.to_string(), kebab(&project.name)] { Self::read(&self.place(Some(&project.org())).join(name))?; }
            Self::write_file(&folder, &project)?;
        }
        Ok(Found { project, folder, work_dir })
    }

    fn validate_record(id: &str, project: &Project) -> Result<()> {
        records::check("project", id)?;
        anyhow::ensure!(project.id == id && !id.is_empty(), "Stored project id mismatch");
        let mut parts = Path::new(id).components();
        anyhow::ensure!(matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none() && !id.contains(['/', '\\', ':']), "Invalid stored project id");
        anyhow::ensure!(matches!(project.kind.as_str(), "dedicated" | "linked"), "Invalid stored project kind");
        if project.kind == "linked" { anyhow::ensure!(Path::new(project.path.as_deref().context("Linked project path")?).is_absolute(), "Invalid stored project path"); }
        Ok(())
    }

    fn native_entries(&self, include_removed: bool) -> Result<std::collections::BTreeMap<String, (PathBuf, String)>> {
        let mut rows = std::collections::BTreeMap::new();
        for entry in self.folders()? {
            if !entry.file_type()?.is_dir() { continue; }
            let body = match std::fs::read_to_string(entry.path().join(".agents").join(FILE)) {
                Ok(body) => body,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    if !include_removed { continue; }
                    match std::fs::read_to_string(entry.path().join(".agents").join(REMOVED)) {
                        Ok(body) => body,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                        Err(error) => return Err(error.into()),
                    }
                }
                Err(error) => return Err(error.into()),
            };
            let project: Project = serde_json::from_str(&body)?;
            Self::validate_record(&project.id, &project)?;
            anyhow::ensure!(rows.insert(project.id, (entry.path(), body)).is_none(), "Duplicate native project id");
        }
        Ok(rows)
    }

    /// Explicit native metadata snapshot for offline copy; removed projects are not exported.
    /// Caller must stop all other writers, including other processes.
    pub fn native_records(&self) -> Result<Vec<(String, String, String)>> {
        let _guard = lock();
        self.native_entries(false)?.into_iter().map(|(id, (_, body))| Ok((id, serde_json::from_str::<Project>(&body)?.org(), body))).collect()
    }

    pub(super) fn native_projects(&self) -> Result<Vec<Found>> {
        let _guard = lock();
        self.native_entries(false)?.into_values().map(|(folder, body)| {
            let project: Project = serde_json::from_str(&body)?;
            let work_dir = project.path.as_ref().map(PathBuf::from).filter(|_| project.kind == "linked")
                .unwrap_or_else(|| folder.clone());
            Ok(Found { project, folder, work_dir })
        }).collect()
    }

    /// Imports metadata without routing/replicas or copying the user's working files.
    /// Existing active/removed ids reuse their local folder; copy is an explicit restore.
    pub fn merge_native(&self, id: &str, org: &str, body: &str) -> Result<Found> {
        let _guard = lock();
        let project: Project = serde_json::from_str(body)?;
        Self::validate_record(id, &project)?;
        anyhow::ensure!(org == project.org(), "Native project organisation mismatch");
        let existing = self.native_entries(true)?;
        if let Some((_, saved)) = existing.get(id).filter(|_| project.kind == "linked") {
            let local: Project = serde_json::from_str(saved)?;
            anyhow::ensure!(local.kind == "linked" && local.path == project.path, "Linked project folder mismatch");
        }
        let folder = existing.get(id).map(|(path, _)| path.clone()).unwrap_or_else(|| free_folder(&self.place(Some(org)), id));
        let work_dir = if project.kind == "linked" { PathBuf::from(project.path.as_ref().context("Linked project path")?) } else { folder.clone() };
        anyhow::ensure!(work_dir.is_absolute(), "Invalid stored project path");
        Self::write_native_file(&folder, body)?;
        Ok(Found { project, folder, work_dir })
    }

    pub fn list(&self) -> Result<Vec<Found>> {
        let _guard = lock();
        self.list_inner()
    }

    pub(super) fn list_inner(&self) -> Result<Vec<Found>> {
        let mut found = Vec::new();
        for local in self.local() { if records::files_primary("project", &local.project.id)? { found.push(local); } }
        for (id, body) in records::list_with_ids("project")? {
            if records::files_primary("project", &id)? { continue; }
            match self.stored(&id, &body) {
                Ok(project) => found.push(project),
                Err(_) => { unreadable::name("project", &id); }
            }
        }
        found.sort_by(|a, b| b.project.updated.cmp(&a.project.updated));
        Ok(found)
    }

    pub fn get(&self, id: &str) -> Result<Option<Found>> {
        let _guard = lock();
        self.get_inner(id)
    }

    pub(super) fn get_inner(&self, id: &str) -> Result<Option<Found>> {
        if self.homes.is_some() {
            if let Some(home) = super::homes::get(id)? { return Ok(Some(home)); }
        }
        self.own(id)
    }

    /// A project that has a record: what can be changed
    fn own(&self, id: &str) -> Result<Option<Found>> {
        if records::files_primary("project", id)? { return Ok(self.local().into_iter().find(|f| f.project.id == id)); }
        records::get("project", id)?.map(|body| self.stored(id, &body)).transpose()
    }

    /// A new dedicated project of `user`, in the organisation the user has open: a new folder named after its id
    pub fn create(&self, user: &str, name: &str, app: Option<Value>) -> Result<Found> {
        let _guard = lock();
        let name = check_name(name)?;
        let (time, org) = (now(), open_org(user)?);
        let id = new_id();
        let folder = free_folder(&self.place(org.as_deref()), &id);
        std::fs::create_dir_all(&folder)?;
        let project = Project { id, name, kind: "dedicated".into(), path: None, created: time.clone(), updated: time, owner: Some(user.into()), org_id: org, share: None, members: Vec::new(), opened: None, revision: 1, app, later: Default::default() };
        Self::write(&folder, &project)?;
        Self::read(&folder)?.context("project written")
    }

    /// A folder as a project: the project that already has it, else a new linked one (a folder
    /// inside the workspace that is a dedicated project's folder is that project)
    pub fn link(&self, user: &str, path: &Path, name: Option<&str>, app: Option<Value>) -> Result<(Found, bool)> {
        let _guard = lock();
        anyhow::ensure!(path.is_absolute(), "The folder path must be absolute");
        anyhow::ensure!(path.is_dir(), "No folder at {}", path.display());
        if let Some(existing) = self.list_inner()?.into_iter().find(|f| same_place(&f.work_dir, path)) {
            // Somebody else's project: no name and no id of it
            anyhow::ensure!(existing.project.role(user)?.is_some(), "This folder cannot be used");
            return Ok((existing, false));
        }
        anyhow::ensure!(!same_place(path, &self.root), "The workspace folder itself cannot be a project");
        anyhow::ensure!(!same_place(path, &self.root.join(super::sources::FOLDER)), "The folder of the Personal sources cannot be a project");
        anyhow::ensure!(!path.ancestors().any(|at| same_place(at, &super::artifacts::root())), "The folder of the artifacts cannot be a project");
        anyhow::ensure!(!self.homes.as_ref().is_some_and(|homes| path.ancestors().any(|at| same_place(at, homes))), "A folder of an organisation cannot be a project: it holds the organisation's own files");
        let fallback = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Folder".into());
        let name = check_name(name.unwrap_or(&fallback))?;
        let id = new_id();
        let (time, org) = (now(), open_org(user)?);
        let place = self.place(org.as_deref());
        // A folder directly in the workspace becomes a dedicated project of Personal in place
        let inside = place == self.root && path.parent().is_some_and(|parent| same_place(parent, &self.root));
        let (folder, kind, linked) = if inside { (path.to_path_buf(), "dedicated", None) } else { (free_folder(&place, &id), "linked", Some(path.to_string_lossy().trim_start_matches(r"\\?\").to_string())) };
        std::fs::create_dir_all(&folder)?;
        Self::read(&folder)?;
        let project = Project { id, name, kind: kind.into(), path: linked, created: time.clone(), updated: time, owner: Some(user.into()), org_id: org, share: None, members: Vec::new(), opened: None, revision: 1, app, later: Default::default() };
        Self::write(&folder, &project)?;
        Ok((Self::read(&folder)?.context("project written")?, true))
    }

    /// Changes its name or the app's fields (`change`)
    pub fn update(&self, id: &str, revision: u64, name: Option<&str>, app: Option<Option<Value>>) -> Result<Found> {
        self.change(id, revision, Change { name: name.map(str::to_string), app, ..Default::default() })
    }

    /// Changes a project. `revision` must be the one the caller read; a stale change is refused.
    /// Only users of its organisation can be listed.
    pub fn change(&self, id: &str, revision: u64, change: Change) -> Result<Found> {
        let Change { name, app, share, members } = change;
        let _guard = lock();
        let found = self.own(id)?.context("project_not_found")?;
        anyhow::ensure!(found.project.revision == revision, "stale: the project changed since it was read (revision {} now)", found.project.revision);
        let mut project = found.project.clone();
        let next_revision = project.revision.checked_add(1).context("Project revision exhausted")?;
        let folder = found.folder.clone();
        if let Some(share) = share {
            anyhow::ensure!(matches!(share.as_str(), "owner" | "members" | "org"), "`share` is owner, members or org");
            project.share = (share != "owner").then_some(share);
        }
        if let Some(mut members) = members {
            members.sort();
            members.dedup();
            let org = project.org();
            for member in &members {
                anyhow::ensure!(!directory::is_team(member), "'{member}' is a team: a project is given to it with orgs.update_team");
                anyhow::ensure!(directory::in_org(&org, member)?, "'{member}' is not in the organisation of this project");
            }
            project.members = members;
        }
        if let Some(name) = name {
            project.name = check_name(&name)?;
        }
        if let Some(app) = app {
            project.app = app;
        }
        project.revision = next_revision;
        project.updated = now();
        Self::write(&folder, &project)?;
        Self::read(&folder)?.context("project written")
    }

    /// Puts the project into another organisation, which its owner is in; the people it was opened to are
    /// of the one it leaves. Its folder goes along. The lock is held.
    pub(super) fn move_to(&self, id: &str, org: &str) -> Result<()> {
        let found = self.own(id)?.context("project_not_found")?;
        let mut project = found.project;
        project.org_id = Some(org.into());
        (project.share, project.members) = (None, Vec::new());
        project.revision = project.revision.checked_add(1).context("Project revision exhausted")?;
        let (place, mut folder) = (self.place(Some(org)), found.folder);
        if folder.exists() && !folder.parent().is_some_and(|parent| same_place(parent, &place)) {
            let target = free_folder(&place, id);
            std::fs::create_dir_all(&place)?;
            std::fs::rename(&folder, &target).context("The project folder could not be moved (a file in it may be open)")?;
            folder = target;
        }
        Self::write(&folder, &project)
    }

    /// Records that the project was opened (IDE recent folders)
    pub fn touch(&self, id: &str) -> Result<Found> {
        let _guard = lock();
        let found = self.own(id)?.context("project_not_found")?;
        let mut project = found.project.clone();
        project.opened = Some(now());
        Self::write(&found.folder, &project)?;
        Self::read(&found.folder)?.context("project written")
    }

    /// Takes the project out of the list; no file of the user is deleted
    pub fn remove(&self, id: &str) -> Result<Found> {
        let _guard = lock();
        let found = self.own(id)?.context("project_not_found")?;
        records::delete_native("project", id)?;
        if !found.project.teams()?.is_empty() {
            let without = |org: &mut directory::Org| { org.teams.iter_mut().for_each(|team| team.projects.retain(|one| one != id)); anyhow::Ok(()) };
            directory::change_org(&found.project.org(), without)?.transpose()?;
        }
        let dir = found.folder.join(".agents");
        std::fs::create_dir_all(&dir)?;
        let target = dir.join(REMOVED);
        if target.exists() {
            std::fs::remove_file(&target)?;
        }
        if dir.join(FILE).exists() { std::fs::rename(dir.join(FILE), target)?; }
        else { std::fs::write(target, saved(|| serde_json::to_vec_pretty(&found.project))?)?; }
        Ok(found)
    }

    /// The working folder and the agent folder of a project, for a chat request
    pub fn dirs(&self, id: &str) -> Result<Option<crate::ProjectDirs>> {
        let Some(found) = self.get(id)? else { return Ok(None) };
        std::fs::create_dir_all(&found.work_dir).ok();
        let agents_home = (found.work_dir != found.folder).then(|| found.folder.clone());
        Ok(Some(crate::ProjectDirs { id: id.to_string(), work: found.work_dir, agents_home, teams: Vec::new() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(test)]
    struct CheckedProjects(Projects);
    impl std::ops::Deref for CheckedProjects { type Target = Projects; fn deref(&self) -> &Projects { &self.0 } }
    impl CheckedProjects {
        fn list(&self) -> Vec<Found> { self.0.list().expect("project list") }
        fn dirs(&self, id: &str) -> Option<crate::ProjectDirs> { self.0.dirs(id).expect("project dirs") }
    }


    fn temp() -> (CheckedProjects, PathBuf) {
        let root = std::env::temp_dir().join(format!("cluaiz-projects-test-{}", uuid::Uuid::new_v4().simple()));
        (CheckedProjects(Projects::new(root.join("workspace"))), root)
    }

    #[test]
    fn test_create_rename_link_and_remove() {
        let (projects, root) = temp();
        assert_eq!(kebab("  Office Report 2026! "), "office-report-2026");
        let office = projects.create("u_owner", "Office Report", None).unwrap();
        assert!(office.project.id.starts_with("prj_") && office.project.id.len() == 20 && office.folder.ends_with(&office.project.id));
        // The same name again is another project
        let second = projects.create("u_owner", "Office report", None).unwrap();
        assert!(second.folder != office.folder && second.project.id != office.project.id);
        // Rename: folder and id stay, a stale revision is refused
        let renamed = projects.update(&office.project.id, 1, Some("Yearly Report"), Some(Some(serde_json::json!({ "icon": "📊" })))).unwrap();
        assert_eq!((&renamed.folder, renamed.project.name.as_str()), (&office.folder, "Yearly Report"));
        assert_eq!((renamed.project.id.as_str(), renamed.project.revision), (office.project.id.as_str(), 2));
        assert!(projects.update(&office.project.id, 1, Some("x"), None).is_err());
        // A folder elsewhere: a linked project, found again by path (any spelling)
        let outside = root.join("Downloads");
        std::fs::create_dir_all(&outside).unwrap();
        let (linked, created) = projects.link("u_owner", &outside, None, None).unwrap();
        assert!(created && linked.project.kind == "linked");
        assert_eq!(linked.folder.file_name().unwrap().to_string_lossy(), linked.project.id);
        let again = projects.link("u_owner", &root.join("Downloads").join("."), None, None).unwrap();
        assert!(!again.1 && again.0.project.id == linked.project.id);
        // The dedicated project's own folder is that project
        assert_eq!(projects.link("u_owner", &renamed.folder, None, None).unwrap().0.project.id, office.project.id);
        let dirs = projects.dirs(&linked.project.id).unwrap();
        assert_eq!((dirs.work.clone(), dirs.agents_home.clone()), (outside.clone(), Some(linked.folder.clone())));
        assert_eq!(projects.list().len(), 3);
        // Remove: the list drops it, the files stay
        std::fs::write(renamed.folder.join("notes.md"), "keep").unwrap();
        projects.remove(&office.project.id).unwrap();
        assert_eq!(projects.list().len(), 2);
        assert!(renamed.folder.join("notes.md").is_file());
        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
#[path = "test_projects_primary.rs"]
mod primary_tests;

#[cfg(test)]
#[path = "test_project_sources.rs"]
mod source_tests;

#[cfg(test)]
#[path = "test_project_concurrency.rs"]
mod concurrency_tests;

#[cfg(test)]
#[path = "test_project_memory_concurrency.rs"]
mod memory_concurrency_tests;

#[cfg(test)]
#[path = "test_projects_copy.rs"]
mod copy_tests;
