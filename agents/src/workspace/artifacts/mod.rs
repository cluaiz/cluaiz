//! Artifacts: what the AI made for a user, one folder each (README.md).
//!
//! ```text
//! <project folder in the workspace>/artifacts/<name>/<name>.<ext>, artifact.json, versions/<n>.<ext>
//! <CLUAIZ_HOME>/workspace/artifacts/                   the owner's, made without a project
//! <CLUAIZ_HOME>/memory/users/<user>/artifacts/         another user's, made without a project
//! ```
//!
//! The folders are the list: nothing else has to agree with them. Only an unchanged record is not
//! read again (`known`).

mod change;
mod folder;
mod known;
mod names;

pub use change::{delete, empty_trash, restore, save, separate, update, Change, New, Saved};
pub use folder::Version;

use super::projects::{self, Project, Projects};
use super::sources;
use crate::memory::{directory, store_for};
use folder::Record;
use serde::{Deserialize, Serialize};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const FOLDER: &str = "artifacts";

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
    /// No such item or version, or one of a place the user may not know of
    NotFound,
    /// The user may read the project, not change it
    ReadOnly,
    Invalid(&'static str),
    TooLarge { limit: u64, size: u64 },
    /// The item is there, its file was removed by hand
    FileMissing,
    Io(std::io::Error),
    /// The projects or organisations could not be read
    Store(anyhow::Error),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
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

/// A folder of artifacts the user may read
#[derive(Clone)]
struct Place {
    /// None: the user's own, without a project
    project: Option<String>,
    folder: PathBuf,
    write: bool,
}

pub struct Item {
    record: Record,
    folder: PathBuf,
    write: bool,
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
    pub project_id: Option<&'a str>,
    pub session_id: Option<&'a str>,
    pub message_id: Option<&'a str>,
    pub created: &'a str,
    pub updated: &'a str,
    pub starred: bool,
    pub pinned: bool,
    pub deleted: Option<&'a str>,
}

impl Item {
    pub fn id(&self) -> &str {
        &self.record.id
    }

    pub fn project(&self) -> Option<&str> {
        self.record.project_id.as_deref()
    }

    pub fn versions(&self) -> &[Version] {
        &self.record.versions
    }

    fn show<'a>(&'a self, mark: folder::Mark, (session_id, message_id): (Option<&'a str>, Option<&'a str>)) -> Shown<'a> {
        let (r, v) = (&self.record, self.record.current());
        Shown {
            id: &r.id,
            title: &r.title,
            kind: r.kind,
            extension: v.map_or("", |v| &v.extension),
            size: v.map_or(0, |v| v.size),
            version: v.map_or(0, |v| v.number),
            project_id: r.project_id.as_deref(),
            session_id,
            message_id,
            created: &r.created,
            updated: &r.updated,
            starred: mark.starred,
            pinned: mark.pinned,
            deleted: r.deleted.as_deref(),
        }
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

/// One user, and what this user may open. Each project and chat is asked for once in an answer
pub struct Viewer {
    user: String,
    chats: RefCell<HashMap<String, bool>>,
    projects: OnceCell<HashMap<String, Project>>,
}

impl Viewer {
    pub fn new(user: &str) -> Self {
        Self { user: user.into(), chats: RefCell::default(), projects: OnceCell::new() }
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    /// Whether the user may open the chat. One that is gone is open to nobody
    fn opens_chat(&self, session: &str) -> bool {
        let ask = || match store_for(session).header(session) {
            Ok(header) => header.is_some_and(|header| directory::may_open(&header, &self.user)),
            Err(error) => {
                tracing::warn!("The chat of an artifact cannot be read: {error:#}");
                false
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

    pub fn show<'a>(&self, item: &'a Item) -> Shown<'a> {
        item.show(item.record.mark(&self.user), item.record.current().map_or((None, None), |version| self.origin(version)))
    }

    /// The chat and the message a version is from, for a user who may open that chat
    pub fn origin<'a>(&self, version: &'a Version) -> (Option<&'a str>, Option<&'a str>) {
        match version.session_id.as_deref().filter(|session| self.opens_chat(session)) {
            Some(session) => (Some(session), version.message_id.as_deref()),
            None => (None, None),
        }
    }

    pub fn get(&self, id: &str) -> Result<Item, Error> {
        readable(&self.user)?.into_iter().find(|item| item.record.id == id).ok_or(Error::NotFound)
    }
}

/// The user's own place, for what was made without a project. Nobody else ever reads it.
fn personal(user: &str) -> Place {
    let home = if user == directory::LOCAL_USER { Projects::default_root() } else { directory::user_dir(user) };
    Place { project: None, folder: home.join(FOLDER), write: true }
}

/// The user's own place, then every project the user may read
fn places(user: &str) -> Result<Vec<Place>, Error> {
    let mut places = vec![personal(user)];
    for found in Projects::shared().list_inner()? {
        if let Some(role) = found.project.role(user)? {
            places.push(Place { project: Some(found.project.id), folder: found.folder.join(FOLDER), write: role != "viewer" });
        }
    }
    Ok(places)
}

/// Whether `user` may know of an item of this project, or without one of this user's own place
pub fn may_see(user: &str, project: Option<&str>, own_of: &str) -> bool {
    match project {
        Some(id) => sources::may_read(user, Some(id)),
        None => user == own_of,
    }
}

fn derived(record: &Record, place: &Place, name: &str) -> String {
    let text = format!("{}\n{}\n{name}", record.id, place.project.as_deref().unwrap_or_default());
    format!("a_{}", &folder::digest(text.as_bytes())[..32])
}

/// The items of a place, by folder name. A folder copied by hand, or put in another project, has
/// the id of the first one in its record: it gets one of its own, the same at every read.
fn scan(place: &Place) -> Vec<Item> {
    let folders: Vec<(String, PathBuf)> = std::fs::read_dir(&place.folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| Some((entry.file_name().into_string().ok().filter(|name| !name.starts_with('.'))?, entry.path())))
        .collect();
    let mut found = known::records(&place.folder, folders);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let at_home = |name: &str, record: &Record| record.folder == name && record.project_id == place.project;
    let mut ids: HashSet<String> = found.iter().filter(|(name, _, record)| at_home(name, record)).map(|(.., record)| record.id.clone()).collect();
    let items = found.into_iter().map(|(name, path, mut record)| {
        let renamed = !record.id.is_empty() && record.project_id == place.project;
        if !at_home(&name, &record) && !(renamed && ids.insert(record.id.clone())) {
            record.id = derived(&record, place, &name);
            record.seen.clear();
        }
        (record.folder, record.project_id) = (name, place.project.clone());
        Item { record, folder: path, write: place.write }
    });
    items.collect()
}

fn all(places: &[Place]) -> Vec<Item> {
    places.iter().flat_map(scan).collect()
}

fn readable(user: &str) -> Result<Vec<Item>, Error> {
    let places = {
        let _guard = projects::lock();
        places(user)?
    };
    Ok(all(&places))
}

#[derive(Default)]
pub struct Filter {
    pub project: Option<String>,
    /// Only the user's own items without a project
    pub personal: bool,
    pub kind: Option<Kind>,
    pub starred: Option<bool>,
    pub pinned: Option<bool>,
    pub trash: bool,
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
    let places = {
        let _guard = projects::lock();
        places(&viewer.user)?
    };
    let asked = |place: &Place| match &filter.project {
        Some(id) => place.project.as_ref() == Some(id),
        None => !filter.personal || place.project.is_none(),
    };
    let mut items = all(&places.into_iter().filter(asked).collect::<Vec<_>>());
    items.retain(|Item { record: r, .. }| {
        let mark = r.mark(&viewer.user);
        r.deleted.is_some() == filter.trash
            && filter.kind.is_none_or(|kind| kind == r.kind)
            && filter.starred.is_none_or(|starred| starred == mark.starred)
            && filter.pinned.is_none_or(|pinned| pinned == mark.pinned)
            && (query.is_empty() || r.title.to_lowercase().contains(&query))
    });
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

