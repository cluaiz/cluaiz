//! Every change of an artifact. All of them hold one lock, so two saves never work on one folder at once.

use super::{folder, names, now, removed, root, root_of, roots, Error, Item, Kind, Version, Viewer};
use crate::memory::directory;
use cluaiz_core::DeleteMode;
use folder::{Record, Seen};
use std::sync::{Mutex, MutexGuard};

/// Longest key and message id a client may send
const KEY_BYTES: usize = 200;

static CHANGES: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    CHANGES.lock().unwrap_or_else(|error| error.into_inner())
}

/// What a client saves
pub struct New {
    pub session_id: String,
    /// The project and the organisation of the chat, from its header
    pub project: Option<String>,
    pub org: String,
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

fn change(viewer: &Viewer, id: &str, edit: impl FnOnce(&mut Item) -> Result<(), Error>) -> Result<Item, Error> {
    let _guard = lock();
    let mut item = viewer.get(id)?;
    edit(&mut item)?;
    Ok(item)
}

/// A new item of `of` its owner, organisation, project and title in the chat, with one version
fn first(of: Record, version: Version, seen: Vec<Seen>, bytes: &[u8]) -> Result<Item, Error> {
    let (created, updated) = (version.created.clone(), version.created.clone());
    let mut record = Record { id: names::new_id(), recovered: false, created, updated, versions: vec![version], seen, marks: Default::default(), later: Default::default(), ..of };
    let folder = folder::create(&root_of(record.org_id.as_deref().unwrap_or_default()), &mut record, bytes)?;
    Ok(Item { record, folder })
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

    // A project the user may not open, or that is gone, is as none: the work is still saved
    let project = viewer.project(new.project.as_deref())?;
    let _guard = lock();
    let mut items: Vec<_> = super::scan().into_iter().filter(|item| viewer.owns(item)).collect();
    if let Some(at) = items.iter().position(|item| item.record.seen.contains(&seen)) {
        return Ok((Saved::Same, items.swap_remove(at)));
    }
    // A second window that saves late must not bring back what the user deleted
    if roots().iter().any(|root| removed::holds(root, &viewer.user, &seen)) {
        return Err(Error::Deleted);
    }
    let of_chat = |item: &Item| -> Result<bool, Error> {
        let r = &item.record;
        Ok(r.kind == new.kind && r.chat_title == title
            && r.versions.iter().any(|v| v.session_id.as_ref() == Some(&new.session_id))
            && r.current().is_some_and(|v| v.extension == extension)
            && viewer.project(r.project_id.as_deref())?.map(|p| &p.id) == project.map(|p| &p.id))
    };
    let mut at = new.id.as_ref().and_then(|id| items.iter().position(|item| item.record.id == *id));
    if at.is_none() {
        for (n, item) in items.iter().enumerate() {
            if of_chat(item)? && at.is_none_or(|best| items[best].record.updated <= item.record.updated) {
                at = Some(n);
            }
        }
    }
    let Some(at) = at else {
        let of = Record {
            id: String::new(),
            recovered: false,
            owner: Some(viewer.user.clone()),
            org_id: Some(project.map_or(new.org, |project| project.org())),
            project_id: project.map(|project| project.id.clone()),
            title: title.clone(),
            kind: new.kind,
            file: String::new(),
            chat_title: title,
            created: String::new(),
            updated: String::new(),
            marks: Default::default(),
            versions: Vec::new(),
            seen: Vec::new(),
            later: Default::default(),
        };
        return Ok((Saved::New, first(of, version, vec![seen], &new.bytes)?));
    };
    let mut item = items.swap_remove(at);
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

/// Renames it, or sets the user's own star or pin. The file keeps its name: a program may have it open.
pub fn update(viewer: &Viewer, id: &str, new: Change) -> Result<Item, Error> {
    let title = new.title.map(|title| names::title(&title).ok_or(Error::Invalid("title"))).transpose()?;
    change(viewer, id, |item| {
        if title.is_some() && !viewer.owns(item) { return Err(Error::NotOwner); }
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

/// Deletes it with all its versions as `mode` says (none: the setting); returns the item as it was, and
/// how it went. The item of another person than the machine's own user never goes into the bin.
pub fn delete(viewer: &Viewer, id: &str, mode: Option<DeleteMode>) -> Result<(Item, DeleteMode), Error> {
    let _guard = lock();
    let item = viewer.own(id)?;
    // On a full disk the item must still go
    if let Err(error) = removed::remember(item.folder.parent().unwrap_or(&item.folder), item.owner(), &item.record) {
        tracing::warn!("The saves of a deleted artifact are not remembered: {error}");
    }
    let went = folder::remove(&item.folder, &item.record, mode, item.owner() == directory::LOCAL_USER)?;
    Ok((item, went))
}

/// Makes the content of a version the newest one
pub fn restore(viewer: &Viewer, id: &str, number: u32) -> Result<Item, Error> {
    change(viewer, id, |item| {
        if !viewer.owns(item) { return Err(Error::NotOwner); }
        if item.record.current().is_some_and(|v| v.number == number) {
            return Ok(());
        }
        let (old, bytes) = item.read(Some(number))?;
        let old = Version { created: now(), made_by: Some(viewer.user.clone()), size: bytes.len() as u64, sha256: folder::digest(&bytes), ..old.clone() };
        Ok(folder::add(&item.folder, &mut item.record, old, &bytes, settings().keep_versions)?)
    })
}

/// One version as an item of its own; returns it and the item it was in. The new item is written
/// first: stopped in between, the version is in both.
pub fn separate(viewer: &Viewer, id: &str, number: u32) -> Result<(Item, Item), Error> {
    let _guard = lock();
    let mut from = viewer.own(id)?;
    if from.record.versions.len() < 2 {
        return Err(Error::Invalid("version"));
    }
    let (version, bytes) = from.read(Some(number))?;
    let version = Version { number: 1, ..version.clone() };
    let seen = from.record.seen.iter().filter(|seen| seen.sha256 == version.sha256).cloned().collect();
    let own = first(from.record.clone(), version, seen, &bytes)?;
    folder::take_out(&from.folder, &mut from.record, number)?;
    Ok((own, from))
}

/// Every item of an organisation that ends stays with its owner, in the owner's Personal, also its folder
pub fn leave_org(org: &str) -> std::io::Result<()> {
    let _guard = lock();
    for mut item in super::scan() {
        let personal = directory::personal_org(item.owner());
        if item.record.org_id.as_deref() == Some(org) && personal != org {
            item.record.org_id = Some(personal);
            folder::save_record(&item.folder, &item.record)?;
        }
        // Asked for every item: a stop between the two would leave it in the folder that is deleted next
        if item.folder.starts_with(root_of(org)) && root_of(org) != root() && item.record.org_id.as_deref() != Some(org) {
            std::fs::create_dir_all(root())?;
            std::fs::rename(&item.folder, root().join(&item.record.id))?;
        }
    }
    Ok(())
}
