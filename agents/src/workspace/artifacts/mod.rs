//! Artifacts: what the AI made for a user, one folder each (README.md): in the `.artifact` of the workspace for
//! Personal, in that of the organisation for work in one.
//!
//! ```text
//! <CLUAIZ_HOME>/workspace/.artifact/<id>/<name>.<ext>, artifact.json, versions/<n>.<ext>
//! <CLUAIZ_HOME>/organisations/<org id>/.artifact/<id>/…
//! ```
//! An item stays where it was made; whose it is stands in its record.
//!
//! The folders are the list: nothing else has to agree with them. Only an unchanged record is not
//! read again (`known`). The folder says nothing about access: whose an item is stands in its record.

mod change;
mod folder;
mod known;
mod names;
mod removed;

pub use change::{delete, leave_org, restore, save, separate, update, Change, New, Saved};
pub use folder::Version;
pub use removed::forget as forget_chat;

use super::projects::{self, Project, Projects};
use crate::memory::{directory, lock, store_for};
use folder::Record;
use serde::{Deserialize, Serialize};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

/// In the workspace. No file method opens it (`cep::roots::closed`)
pub const FOLDER: &str = ".artifact";

/// The place of Personal, and of what organisations made before 0.5.0
pub fn root() -> PathBuf {
    Projects::default_root().join(FOLDER)
}

/// Where new items of an organisation go
fn root_of(org: &str) -> PathBuf {
    directory::org_home(org).map_or_else(root, |home| home.join(FOLDER))
}

/// Every place with artifacts
pub fn roots() -> Vec<PathBuf> {
    let homes = std::fs::read_dir(directory::homes_root()).into_iter().flatten().flatten().map(|entry| entry.path().join(FOLDER));
    std::iter::once(root()).chain(homes).collect()
}

/// The words of the `type` field and of the extension a file without a readable record has
const KINDS: [(Kind, &str, &[&str]); 7] = [
    (Kind::Page, "page", &["html", "htm"]),
    (Kind::Drawing, "drawing", &["svg"]),
    (Kind::Document, "document", &["md", "txt", "pdf", "doc", "docx"]),
    (Kind::Picture, "picture", &["png", "jpg", "jpeg", "gif", "webp"]),
    (Kind::Table, "table", &["csv", "xlsx"]),
    (Kind::Slides, "slides", &["pptx"]),
    (Kind::File, "file", &[]),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Page,
    Drawing,
    Document,
    Picture,
    Table,
    Slides,
    File,
}

impl Kind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|(kind, ..)| *kind == self).map_or("file", |(_, name, _)| name)
    }

    pub fn parse(name: &str) -> Option<Self> {
        KINDS.iter().find(|(_, known, _)| *known == name).map(|(kind, ..)| *kind)
    }

    fn of(extension: &str) -> Self {
        KINDS.iter().find(|(.., extensions)| extensions.contains(&extension)).map_or(Kind::File, |(kind, ..)| *kind)
    }
}

#[derive(Debug)]
pub enum Error {
    /// No such item or version, or one the user may not know of
    NotFound,
    /// The user reads it in a shared chat; only its owner changes it
    NotOwner,
    /// This save was in an item that was deleted since
    Deleted,
    Invalid(&'static str),
    TooLarge { limit: u64, size: u64 },
    /// The item is there, its file was removed by hand
    FileMissing,
    /// It was not deleted
    Delete(cluaiz_core::DeleteError),
    Io(std::io::Error),
    /// The projects or organisations could not be read
    Store(anyhow::Error),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<cluaiz_core::DeleteError> for Error {
    fn from(error: cluaiz_core::DeleteError) -> Self {
        Self::Delete(error)
    }
}

impl From<anyhow::Error> for Error {
    fn from(error: anyhow::Error) -> Self {
        Self::Store(error)
    }
}

fn stamp(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn now() -> String {
    stamp(chrono::Utc::now())
}

pub struct Item {
    record: Record,
    folder: PathBuf,
}

/// What a list and every answer show of an item
#[derive(Serialize)]
pub struct Shown<'a> {
    pub id: &'a str,
    pub title: &'a str,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub extension: &'a str,
    pub size: u64,
    pub version: u32,
    /// Who made it, and the organisation it belongs to (the personal one of its maker for Personal)
    pub owner: &'a str,
    pub org_id: String,
    pub project_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub message_id: Option<&'a str>,
    pub created: &'a str,
    pub updated: &'a str,
    pub starred: bool,
    pub pinned: bool,
}

impl Item {
    pub fn id(&self) -> &str {
        &self.record.id
    }

    pub fn owner(&self) -> &str {
        self.record.owner.as_deref().unwrap_or(directory::LOCAL_USER)
    }

    pub fn versions(&self) -> &[Version] {
        &self.record.versions
    }

    fn version(&self, number: Option<u32>) -> Result<&Version, Error> {
        match number {
            Some(number) => self.record.versions.iter().find(|v| v.number == number),
            None => self.record.current(),
        }
        .ok_or(Error::NotFound)
    }

    /// The file and the bytes of a version (default: the newest)
    pub fn read(&self, number: Option<u32>) -> Result<(&Version, Vec<u8>), Error> {
        let version = self.version(number)?;
        Ok((version, folder::content(&self.folder, &self.record, version)?))
    }

    pub fn path(&self, number: Option<u32>) -> Result<PathBuf, Error> {
        Ok(folder::file_of(&self.folder, &self.record, self.version(number)?))
    }
}

/// Whether an item of this owner is the user's: the owner alone, by the one access rule
/// (`directory::role`), so the machine's own user has what its owner can no longer be found for.
/// Neither a shared project nor a role in an organisation opens it; a shared chat does, to read (`Viewer::sees`).
pub fn owns(user: &str, owner: &str) -> bool {
    let thing = directory::Thing { owner: Some(owner), org: directory::personal_org(owner), share: None, members: &[] };
    directory::role(&thing, user).map(|role| role.as_deref() == Some("owner")).unwrap_or_else(|error| {
        tracing::warn!("Artifact access check failed: {error:#}");
        false
    })
}

/// One user, and what this user may open. Each owner, project and chat is asked for once in an answer
pub struct Viewer {
    user: String,
    owners: RefCell<HashMap<String, bool>>,
    /// The chats asked for: whether the user may open it, and whether its owner shared it
    chats: RefCell<HashMap<String, (bool, bool)>>,
    projects: OnceCell<HashMap<String, Project>>,
}

impl Viewer {
    pub fn new(user: &str) -> Self {
        Self { user: user.into(), owners: RefCell::default(), chats: RefCell::default(), projects: OnceCell::new() }
    }

    fn owns(&self, item: &Item) -> bool {
        *self.owners.borrow_mut().entry(item.owner().into()).or_insert_with(|| owns(&self.user, item.owner()))
    }

    /// Its owner sees an item, and who may open the chat it is from when that chat was shared. Every version
    /// must be from such a chat: one made later in a private chat closes the item again. What was made in a locked
    /// chat, project or organisation is behind that lock
    fn sees(&self, item: &Item) -> bool {
        let shared = |v: &Version| v.session_id.as_deref().is_some_and(|session| self.chat(session) == (true, true));
        let org = item.record.org_id.clone().unwrap_or_else(|| directory::personal_org(item.owner()));
        let chats = item.versions().iter().filter_map(|version| version.session_id.as_deref());
        if lock::of_item(&self.user, chats, item.record.project_id.as_deref(), &org).is_some() { return false; }
        self.owns(item) || (!item.versions().is_empty() && item.versions().iter().all(shared))
    }

    /// Whether the user may open the chat, and whether it was shared. One that is gone is open to nobody
    fn chat(&self, session: &str) -> (bool, bool) {
        let ask = || match store_for(session).header(session) {
            Ok(header) => header.map_or((false, false), |header| (directory::may_open(&header, &self.user), matches!(header.share.as_deref(), Some("members" | "org")))),
            Err(error) => {
                tracing::warn!("The chat of an artifact cannot be read: {error:#}");
                (false, false)
            }
        };
        *self.chats.borrow_mut().entry(session.into()).or_insert_with(ask)
    }

    /// The project, when it is there and the user may open it
    fn project(&self, id: Option<&str>) -> Result<Option<&Project>, Error> {
        let Some(id) = id else { return Ok(None) };
        if self.projects.get().is_none() {
            let _guard = projects::lock();
            let mut open = HashMap::new();
            for found in Projects::shared().list_inner()? {
                if found.project.role(&self.user)?.is_some() {
                    open.insert(found.project.id.clone(), found.project);
                }
            }
            let _ = self.projects.set(open);
        }
        Ok(self.projects.get().and_then(|open| open.get(id)))
    }

    pub fn show<'a>(&'a self, item: &'a Item) -> Result<Shown<'a>, Error> {
        let (r, v) = (&item.record, item.record.current());
        let mark = r.mark(&self.user);
        let (session_id, message_id) = v.map_or((None, None), |v| self.origin(v));
        Ok(Shown {
            id: &r.id,
            title: &r.title,
            kind: r.kind,
            extension: v.map_or("", |v| &v.extension),
            size: v.map_or(0, |v| v.size),
            version: v.map_or(0, |v| v.number),
            owner: item.owner(),
            org_id: r.org_id.clone().unwrap_or_else(|| directory::personal_org(item.owner())),
            project_id: self.project(r.project_id.as_deref())?.map(|project| project.id.as_str()),
            session_id,
            message_id,
            created: &r.created,
            updated: &r.updated,
            starred: mark.starred,
            pinned: mark.pinned,
        })
    }

    /// The chat and the message a version is from, for a user who may open that chat
    pub fn origin<'a>(&self, version: &'a Version) -> (Option<&'a str>, Option<&'a str>) {
        match version.session_id.as_deref().filter(|session| self.chat(session).0) {
            Some(session) => (Some(session), version.message_id.as_deref()),
            None => (None, None),
        }
    }

    pub fn get(&self, id: &str) -> Result<Item, Error> {
        roots().iter().find_map(|root| folder::open(root, id)).filter(|item| self.sees(item)).ok_or(Error::NotFound)
    }

    /// An item to change
    fn own(&self, id: &str) -> Result<Item, Error> {
        let item = self.get(id)?;
        if self.owns(&item) { Ok(item) } else { Err(Error::NotOwner) }
    }

    fn all(&self) -> Vec<Item> {
        scan().into_iter().filter(|item| self.sees(item)).collect()
    }
}

/// Every item of the machine
fn scan() -> Vec<Item> {
    roots().iter().flat_map(|root| scan_place(root)).collect()
}

fn scan_place(root: &std::path::Path) -> Vec<Item> {
    let entries = std::fs::read_dir(root).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let folders = entries.filter_map(|entry| Some((entry.file_name().into_string().ok().filter(|name| names::is_id(name))?, entry.path()))).collect();
    known::records(root, folders).into_iter().map(|(folder, record)| Item { record, folder }).collect()
}

#[derive(Default)]
pub struct Filter {
    /// Only items of this organisation (a Personal too)
    pub org: Option<String>,
    pub project: Option<String>,
    /// Only items without a project the user may open
    pub personal: bool,
    pub kind: Option<Kind>,
    pub starred: Option<bool>,
    pub pinned: Option<bool>,
    /// Part of the title, in any case
    pub query: Option<String>,
    pub limit: usize,
    /// `next` of the page before
    pub after: Option<String>,
}

pub struct Page {
    pub items: Vec<Item>,
    pub total: usize,
    pub next: Option<String>,
}

/// Newest change of content first. A page goes on after the last item of the one before, so a new
/// item in between moves nothing.
pub fn list(viewer: &Viewer, filter: &Filter) -> Result<Page, Error> {
    let query = filter.query.as_deref().map(|text| text.trim().to_lowercase()).unwrap_or_default();
    let mut items = viewer.all();
    items.retain(|Item { record: r, .. }| {
        let mark = r.mark(&viewer.user);
        filter.org.as_ref().is_none_or(|org| r.org_id.clone().unwrap_or_else(|| directory::personal_org(r.owner.as_deref().unwrap_or(directory::LOCAL_USER))) == *org)
            && filter.kind.is_none_or(|kind| kind == r.kind)
            && filter.starred.is_none_or(|starred| starred == mark.starred)
            && filter.pinned.is_none_or(|pinned| pinned == mark.pinned)
            && (query.is_empty() || r.title.to_lowercase().contains(&query))
    });
    if filter.project.is_some() || filter.personal {
        let mut asked = Vec::new();
        for item in items {
            let project = viewer.project(item.record.project_id.as_deref())?.map(|project| &project.id);
            if project == filter.project.as_ref() {
                asked.push(item);
            }
        }
        items = asked;
    }
    let mark = |item: &Item| format!("{}|{}", item.record.updated, item.record.id);
    items.sort_by_cached_key(|item| std::cmp::Reverse(mark(item)));
    let total = items.len();
    if let Some(after) = &filter.after {
        items.retain(|item| mark(item) < *after);
    }
    let next = (items.len() > filter.limit).then(|| items.get(filter.limit.saturating_sub(1)).map(mark)).flatten();
    items.truncate(filter.limit);
    Ok(Page { items, total, next })
}
