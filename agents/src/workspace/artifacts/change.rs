//! Every change of an artifact. All of them hold the lock of the project folders, so two saves, or
//! a save and a renamed project, never work on one folder at once.

use super::{folder, names, now, personal, places, projects, stamp, Error, Item, Kind, Place, Version, Viewer};
use crate::memory::directory;
use folder::{Record, Seen};
use std::time::{Duration, SystemTime};

/// Longest key and message id a client may send
const KEY_BYTES: usize = 200;
/// A folder left half written by a stopped Engine is removed after this time
const LEFT_OVER: Duration = Duration::from_secs(24 * 60 * 60);

/// What a client saves
pub struct New {
    pub session_id: String,
    /// The project of the chat, from its header
    pub project: Option<String>,
    pub message_id: Option<String>,
    pub key: String,
    /// The item the user had open
    pub id: Option<String>,
    pub title: String,
    pub kind: Kind,
    pub extension: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Saved {
    New,
    Version,
    /// It was there already
    Same,
}

fn settings() -> cluaiz_core::ArtifactSettings {
    cluaiz_core::Settings::current().artifacts
}

fn writable(items: &mut Vec<Item>, id: &str) -> Result<Item, Error> {
    let at = items.iter().position(|item| item.record.id == id).ok_or(Error::NotFound)?;
    let item = items.swap_remove(at);
    if item.write { Ok(item) } else { Err(Error::ReadOnly) }
}

fn change(viewer: &Viewer, id: &str, edit: impl FnOnce(&mut Item) -> Result<(), Error>) -> Result<Item, Error> {
    let _guard = projects::lock();
    let mut item = writable(&mut super::all(&places(&viewer.user)?), id)?;
    edit(&mut item)?;
    Ok(item)
}

fn first(place: &Place, title: String, kind: Kind, version: Version, seen: Vec<Seen>, chat_title: String, bytes: &[u8]) -> Result<Item, Error> {
    let mut record = Record {
        id: format!("a_{}", uuid::Uuid::new_v4().simple()),
        title,
        kind,
        file: String::new(),
        chat_title,
        project_id: place.project.clone(),
        folder: String::new(),
        created: version.created.clone(),
        updated: version.created.clone(),
        marks: Default::default(),
        deleted: None,
        versions: vec![version],
        seen,
        later: Default::default(),
    };
    let folder = folder::create(&place.folder, &mut record, bytes)?;
    Ok(Item { record, folder, write: place.write })
}

/// Saves what a chat made: the same key and content once, else a version of the item the user had
/// open, else of the item of the same chat, type and title, else a new item.
pub fn save(viewer: &Viewer, new: New) -> Result<(Saved, Item), Error> {
    let limits = settings();
    if new.bytes.len() as u64 > limits.max_file_bytes() {
        return Err(Error::TooLarge { limit: limits.max_file_bytes(), size: new.bytes.len() as u64 });
    }
    let title = names::title(&new.title).ok_or(Error::Invalid("title"))?;
    let extension = names::extension(&new.extension).ok_or(Error::Invalid("extension"))?;
    if new.key.is_empty() || new.key.len() > KEY_BYTES {
        return Err(Error::Invalid("key"));
    }
    if new.message_id.as_ref().is_some_and(|id| id.len() > KEY_BYTES) {
        return Err(Error::Invalid("message_id"));
    }
    let seen = Seen { session_id: new.session_id.clone(), key: new.key, sha256: folder::digest(&new.bytes), later: Default::default() };
    let version = Version {
        number: 1,
        created: now(),
        size: new.bytes.len() as u64,
        extension: extension.clone(),
        sha256: seen.sha256.clone(),
        session_id: Some(new.session_id.clone()),
        message_id: new.message_id,
        made_by: Some(viewer.user.clone()),
        later: Default::default(),
    };

    let _guard = projects::lock();
    let places = places(&viewer.user)?;
    // A project the user may not know of, or that is gone, is as none: the work is still saved
    let place = places.iter().find(|place| new.project.is_some() && place.project == new.project).cloned().unwrap_or_else(|| personal(&viewer.user));
    let mut items = super::all(&places);
    // Also in Trash: a second window that saves late must not bring back what the user removed
    if let Some(at) = items.iter().position(|item| item.record.seen.contains(&seen)) {
        let item = items.swap_remove(at);
        return if item.write { Ok((Saved::Same, item)) } else { Err(Error::ReadOnly) };
    }
    let live = |item: &&Item| item.record.deleted.is_none();
    let open = new.id.as_ref().and_then(|id| items.iter().filter(live).find(|item| item.record.id == *id));
    let of_chat = |item: &&Item| {
        let r = &item.record;
        r.project_id == place.project && r.kind == new.kind && r.chat_title == title
            && r.versions.iter().any(|v| v.session_id.as_ref() == Some(&new.session_id))
            && r.current().is_some_and(|v| v.extension == extension)
    };
    let known = open.or_else(|| items.iter().filter(live).filter(of_chat).max_by(|a, b| a.record.updated.cmp(&b.record.updated)));
    let Some(id) = known.map(|item| item.record.id.clone()) else {
        if !place.write {
            return Err(Error::ReadOnly);
        }
        return Ok((Saved::New, first(&place, title.clone(), new.kind, version, vec![seen], title, &new.bytes)?));
    };
    let mut item = writable(&mut items, &id)?;
    let same = item.read(None).is_ok_and(|(current, bytes)| current.extension == extension && bytes == new.bytes);
    item.record.remember(seen);
    if same {
        folder::save_record(&item.folder, &item.record)?;
        return Ok((Saved::Same, item));
    }
    folder::add(&item.folder, &mut item.record, version, &new.bytes, limits.keep_versions)?;
    Ok((Saved::Version, item))
}

#[derive(Default)]
pub struct Change {
    pub title: Option<String>,
    pub starred: Option<bool>,
    pub pinned: Option<bool>,
}

/// Renames it, or sets the user's own star or pin. The folder keeps its name: a program may have the file open.
pub fn update(viewer: &Viewer, id: &str, new: Change) -> Result<Item, Error> {
    let title = new.title.map(|title| names::title(&title).ok_or(Error::Invalid("title"))).transpose()?;
    change(viewer, id, |item| {
        let r = &mut item.record;
        r.title = title.unwrap_or_else(|| r.title.clone());
        if new.starred.is_some() || new.pinned.is_some() {
            let mark = r.marks.entry(viewer.user.clone()).or_default();
            mark.starred = new.starred.unwrap_or(mark.starred);
            mark.pinned = new.pinned.unwrap_or(mark.pinned);
        }
        Ok(folder::save_record(&item.folder, r)?)
    })
}

/// To Trash, or with `forever` out of it for good; returns the item as it was then
pub fn delete(viewer: &Viewer, id: &str, forever: bool) -> Result<Item, Error> {
    change(viewer, id, |item| {
        if forever {
            if item.record.deleted.is_none() {
                return Err(Error::Invalid("forever"));
            }
            return Ok(folder::remove(&item.folder, &item.record)?);
        }
        if item.record.deleted.is_none() {
            item.record.deleted = Some(now());
            folder::save_record(&item.folder, &item.record)?;
        }
        Ok(())
    })
}

/// Out of Trash; with `version`, the content of that version as the newest one
pub fn restore(viewer: &Viewer, id: &str, version: Option<u32>) -> Result<Item, Error> {
    change(viewer, id, |item| {
        item.record.deleted = None;
        let current = item.record.current().map(|v| v.number);
        let Some(number) = version.filter(|number| Some(*number) != current) else {
            return Ok(folder::save_record(&item.folder, &item.record)?);
        };
        let (old, bytes) = item.read(Some(number))?;
        let old = Version { created: now(), made_by: Some(viewer.user.clone()), size: bytes.len() as u64, sha256: folder::digest(&bytes), ..old.clone() };
        Ok(folder::add(&item.folder, &mut item.record, old, &bytes, settings().keep_versions)?)
    })
}

/// One version as an item of its own; returns it and the item it was in. The new item is written
/// first: stopped in between, the version is in both.
pub fn separate(viewer: &Viewer, id: &str, number: u32) -> Result<(Item, Item), Error> {
    let _guard = projects::lock();
    let places = places(&viewer.user)?;
    let mut from = writable(&mut super::all(&places), id)?;
    if from.record.deleted.is_some() || from.record.versions.len() < 2 {
        return Err(Error::Invalid("version"));
    }
    let place = places.iter().find(|place| place.project == from.record.project_id).ok_or(Error::NotFound)?;
    let (version, bytes) = from.read(Some(number))?;
    let version = Version { number: 1, ..version.clone() };
    let seen = from.record.seen.iter().filter(|seen| seen.sha256 == version.sha256).cloned().collect();
    let own = first(place, from.record.title.clone(), from.record.kind, version, seen, from.record.chat_title.clone(), &bytes)?;
    folder::take_out(&from.folder, &mut from.record, number)?;
    Ok((own, from))
}

/// Removes what is in Trash for longer than the setting, in every place, and folders a stopped
/// Engine left half written. Returns the removed items with the user whose own place they were in.
pub fn empty_trash(at: chrono::DateTime<chrono::Utc>) -> Result<Vec<(Item, String)>, Error> {
    let days = settings().trash_days;
    let _guard = projects::lock();
    let owner = directory::LOCAL_USER.to_string();
    let mut all: Vec<(Place, String)> = places(&owner)?.into_iter().map(|place| (place, owner.clone())).collect();
    all.extend(directory::list_users()?.into_iter().filter(|user| user.id != owner).map(|user| (personal(&user.id), user.id)));
    let mut removed = Vec::new();
    let oldest = stamp(at - chrono::Duration::days(days.into()));
    for (place, user) in all {
        for entry in std::fs::read_dir(&place.folder).into_iter().flatten().flatten() {
            let old = || entry.metadata().and_then(|data| data.modified()).is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age > LEFT_OVER));
            if entry.file_name().to_string_lossy().starts_with(folder::PART) && old() {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        if days == 0 {
            continue;
        }
        for item in super::scan(&place) {
            if item.record.deleted.as_ref().is_some_and(|deleted| *deleted < oldest) {
                match folder::remove(&item.folder, &item.record) {
                    Ok(()) => removed.push((item, user.clone())),
                    Err(error) => tracing::warn!("An artifact in Trash was not removed: {error}"),
                }
            }
        }
    }
    Ok(removed)
}
