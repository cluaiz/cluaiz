//! One artifact on disk: its folder with `artifact.json`, the newest version as a plain file, and
//! the earlier ones in `versions/<number>.<extension>`.
//!
//! The order of the writes keeps the old version readable at every point: the current file is copied
//! to `versions/` first, then replaced, then the record names the new version. While the record does
//! not, `versions/<current>` exists and is what a reader gets.

use super::{names, Error, Kind};
use crate::memory::unreadable;
use cluaiz_core::{DeleteError, DeleteMode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const VERSIONS: &str = "versions";
/// A folder being written or removed; it becomes an item, or is none any more, with one rename
const PART: &str = ".part-";
/// Such a folder is left over after this time
const LEFT_OVER: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;
/// Saves remembered per artifact, so that a client may repeat them
const MAX_SEEN: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub number: u32,
    pub created: String,
    pub size: u64,
    pub extension: String,
    pub sha256: String,
    pub session_id: Option<String>,
    pub message_id: Option<String>,
    /// Who made it (a user's id). None: not known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<String>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

/// A save that was done: the client's key in a chat, and what it sent
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Seen {
    pub session_id: String,
    pub key: String,
    pub sha256: String,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        (&self.session_id, &self.key, &self.sha256) == (&other.session_id, &other.key, &other.sha256)
    }
}

/// What one person set on an item
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Mark {
    #[serde(default)]
    pub starred: bool,
    #[serde(default)]
    pub pinned: bool,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Record {
    /// The name of its folder
    #[serde(skip)]
    pub id: String,
    /// Put together from the other files, because the record could not be read
    #[serde(skip)]
    pub recovered: bool,
    /// Whose it is (a user's id). None: not known, so the machine's own user has it
    #[serde(default)]
    pub owner: Option<String>,
    /// The organisation it was made in
    #[serde(default)]
    pub org_id: Option<String>,
    /// The project of its chat
    #[serde(default)]
    pub project_id: Option<String>,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    /// The file of the newest version
    pub file: String,
    /// The title its chat uses, which finds the next version also after the user renamed it
    pub chat_title: String,
    pub created: String,
    pub updated: String,
    /// By user: a star or a pin is only for who set it
    #[serde(default)]
    pub marks: BTreeMap<String, Mark>,
    /// Oldest first, never empty
    pub versions: Vec<Version>,
    pub seen: Vec<Seen>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl Record {
    pub fn current(&self) -> Option<&Version> {
        self.versions.last()
    }

    pub fn mark(&self, user: &str) -> Mark {
        self.marks.get(user).cloned().unwrap_or_default()
    }

    pub fn remember(&mut self, seen: Seen) {
        if !self.seen.contains(&seen) {
            self.seen.push(seen);
            let extra = self.seen.len().saturating_sub(MAX_SEEN);
            self.seen.drain(..extra);
        }
    }

    fn sound(&self) -> bool {
        let plain = |name: &str| Path::new(name).file_name().is_some_and(|only| only == name) && !name.contains(['/', '\\', ':']);
        plain(&self.file)
            && !self.file.eq_ignore_ascii_case(names::RECORD)
            && !self.versions.is_empty()
            && self.versions.windows(2).all(|pair| pair[0].number < pair[1].number)
            && self.versions.iter().all(|v| names::extension(&v.extension).as_ref() == Some(&v.extension))
    }
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Writes through a file beside it, on disk before the rename, so a reader never sees half a file
pub(super) fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = (|| {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// A removal of something that is not there is done
fn absent(done: std::io::Result<()>) -> std::io::Result<()> {
    match done {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn kept(folder: &Path, version: &Version) -> PathBuf {
    folder.join(VERSIONS).join(format!("{}.{}", version.number, version.extension))
}

/// The item of an id, read from its folder
pub(super) fn open(root: &Path, id: &str) -> Option<super::Item> {
    let folder = Some(root.join(id)).filter(|_| names::is_id(id))?;
    std::fs::symlink_metadata(&folder).ok().filter(|data| data.is_dir())?;
    Some(super::Item { record: read(&folder)?, folder })
}

/// The record of a folder; for a damaged one what the files still tell, None for any other folder
pub(super) fn read(folder: &Path) -> Option<Record> {
    let id = folder.file_name()?.to_string_lossy().to_string();
    record(folder).map(|record| Record { id, ..record })
}

fn record(folder: &Path) -> Option<Record> {
    let path = folder.join(names::RECORD);
    let size = std::fs::metadata(&path).map(|data| data.len()).ok();
    if size.is_some_and(|size| size <= MAX_RECORD_BYTES) {
        let record = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
        if let Some(record) = record.filter(Record::sound) {
            unreadable::forget("artifact", &folder.file_name()?.to_string_lossy());
            return Some(record);
        }
    }
    let record = (size.is_some() || folder.join(VERSIONS).is_dir()).then(|| recover(folder)).flatten()?;
    unreadable::name("artifact", &folder.file_name()?.to_string_lossy());
    Some(record)
}

fn recover(folder: &Path) -> Option<Record> {
    let time = |path: &Path| {
        let at = std::fs::metadata(path).and_then(|data| data.modified()).unwrap_or(std::time::UNIX_EPOCH);
        super::stamp(at.into())
    };
    let version = |number: u32, path: &Path| {
        let extension = names::extension(path.extension()?.to_str()?)?;
        let size = std::fs::metadata(path).ok()?.len();
        Some(Version { number, created: time(path), size, extension, sha256: String::new(), session_id: None, message_id: None, made_by: None, later: Default::default() })
    };
    let files = |dir: &Path| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).collect();
        files.sort();
        files
    };
    let mut versions: Vec<Version> = files(&folder.join(VERSIONS)).iter().filter_map(|path| version(path.file_stem()?.to_str()?.parse().ok()?, path)).collect();
    versions.sort_by_key(|v| v.number);
    versions.dedup_by_key(|v| v.number);
    let main = files(folder).into_iter().find(|path| {
        let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
        !name.starts_with(names::RECORD) && !name.starts_with('.') && !name.ends_with(".part")
    });
    let main = main.and_then(|path| Some((version(versions.last().map_or(1, |v| v.number.saturating_add(1)), &path)?, path)));
    let folder_name = folder.file_name()?.to_string_lossy().to_string();
    let file = match main {
        Some((newest, path)) => {
            versions.push(newest);
            path.file_name()?.to_string_lossy().to_string()
        }
        None => format!("{folder_name}.{}", versions.last()?.extension),
    };
    let (created, updated) = (versions.first()?.created.clone(), versions.last()?.created.clone());
    Some(Record {
        id: String::new(),
        recovered: true,
        owner: None,
        org_id: None,
        project_id: None,
        title: Path::new(&file).file_stem()?.to_string_lossy().to_string(),
        kind: Kind::of(&versions.last()?.extension),
        file,
        chat_title: String::new(),
        created,
        updated,
        marks: BTreeMap::new(),
        versions,
        seen: Vec::new(),
        later: Default::default(),
    })
}

pub(super) fn save_record(folder: &Path, record: &Record) -> std::io::Result<()> {
    let path = folder.join(names::RECORD);
    if path.exists() && !std::fs::read(&path).is_ok_and(|bytes| serde_json::from_slice::<Record>(&bytes).is_ok()) {
        std::fs::copy(&path, folder.join(format!("{}.damaged", names::RECORD)))?;
    }
    write(&path, &cluaiz_core::later::saved(|| serde_json::to_vec_pretty(record))?)
}

/// The folder of a new item with its first version, visible only when it is complete
pub(super) fn create(root: &Path, record: &mut Record, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    sweep(root);
    record.file = format!("{}.{}", names::name(&record.title, record.kind), record.current().map_or("txt", |v| v.extension.as_str()));
    let (folder, part) = (root.join(&record.id), part(root));
    let done = (|| {
        std::fs::create_dir_all(part.join(VERSIONS))?;
        write(&part.join(&record.file), bytes)?;
        save_record(&part, record)?;
        std::fs::rename(&part, &folder)
    })();
    if let Err(error) = done {
        let _ = std::fs::remove_dir_all(&part);
        return Err(error);
    }
    Ok(folder)
}

fn part(root: &Path) -> PathBuf {
    root.join(format!("{PART}{}", uuid::Uuid::new_v4().simple()))
}

/// Removes folders that a stopped Engine left half written or half removed
fn sweep(root: &Path) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let age = || SystemTime::now().duration_since(entry.metadata().ok()?.modified().ok()?).ok();
        if entry.file_name().to_string_lossy().starts_with(PART) && age().is_some_and(|age| age > LEFT_OVER) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Makes `bytes` the newest version and drops the oldest ones over `keep` (0: keep all)
pub(super) fn add(folder: &Path, record: &mut Record, mut version: Version, bytes: &[u8], keep: u32) -> std::io::Result<()> {
    let Some(current) = record.current().cloned() else { return Err(std::io::ErrorKind::InvalidData.into()) };
    let (top, copy) = (folder.join(&record.file), kept(folder, &current));
    if top.is_file() && !copy.exists() {
        std::fs::create_dir_all(folder.join(VERSIONS))?;
        write(&copy, &std::fs::read(&top)?)?;
    }
    version.number = current.number.checked_add(1).ok_or(std::io::ErrorKind::InvalidData)?;
    if version.extension != current.extension {
        record.file = format!("{}.{}", names::name(&record.title, record.kind), version.extension);
    }
    // A number is used again after its version was taken out; a copy left of that one would hide this one
    absent(std::fs::remove_file(kept(folder, &version)))?;
    write(&folder.join(&record.file), bytes)?;
    record.updated = version.created.clone();
    record.versions.push(version);
    let extra = if keep == 0 { 0 } else { record.versions.len().saturating_sub(keep as usize) };
    let dropped: Vec<Version> = record.versions.drain(..extra).collect();
    save_record(folder, record)?;
    if folder.join(&record.file) != top {
        let _ = std::fs::remove_file(top);
    }
    for version in dropped {
        let _ = std::fs::remove_file(kept(folder, &version));
    }
    Ok(())
}

/// Takes one of at least two versions out; the one before the newest becomes the newest
pub(super) fn take_out(folder: &Path, record: &mut Record, number: u32) -> Result<(), Error> {
    let at = record.versions.iter().position(|v| v.number == number).filter(|_| record.versions.len() > 1).ok_or(Error::NotFound)?;
    let newest = at + 1 == record.versions.len();
    let out = record.versions.remove(at);
    record.seen.retain(|seen| seen.sha256 != out.sha256);
    let top = folder.join(&record.file);
    if newest {
        let before = record.current().cloned().ok_or(Error::NotFound)?;
        let bytes = content(folder, record, &before)?;
        if before.extension != out.extension {
            record.file = format!("{}.{}", names::name(&record.title, record.kind), before.extension);
        }
        // Both still in `versions/`, so a reader of the old record finds the version taken out
        let taken = kept(folder, &out);
        if !taken.exists() {
            write(&taken, &std::fs::read(&top)?)?;
        }
        write(&folder.join(&record.file), &bytes)?;
        record.updated = super::now();
        save_record(folder, record)?;
        if folder.join(&record.file) != top {
            let _ = std::fs::remove_file(top);
        }
        let _ = std::fs::remove_file(kept(folder, &before));
    } else {
        save_record(folder, record)?;
    }
    let _ = std::fs::remove_file(kept(folder, &out));
    Ok(())
}

/// The file of a version: the plain file only for the newest one, when no save was cut short
pub(super) fn file_of(folder: &Path, record: &Record, version: &Version) -> PathBuf {
    let copy = kept(folder, version);
    let newest = record.current().is_some_and(|v| v.number == version.number);
    if newest && !copy.is_file() { folder.join(&record.file) } else { copy }
}

/// The bytes of a version. A link that leads out of the folder is refused.
pub(super) fn content(folder: &Path, record: &Record, version: &Version) -> Result<Vec<u8>, Error> {
    let gone = |error: std::io::Error| if error.kind() == std::io::ErrorKind::NotFound { Error::FileMissing } else { Error::Io(error) };
    let real = file_of(folder, record, version).canonicalize().map_err(gone)?;
    if !real.starts_with(folder.canonicalize().map_err(gone)?) {
        return Err(Error::FileMissing);
    }
    std::fs::read(real).map_err(gone)
}

/// The one place where an artifact is deleted: its whole folder into the bin, from where it can be put
/// back as it was, or for good.
pub(super) fn remove(folder: &Path, record: &Record, mode: Option<DeleteMode>, own: bool) -> Result<DeleteMode, DeleteError> {
    let went = cluaiz_core::delete_with(folder, mode, own, |folder| Ok(remove_for_good(folder, record)?))?;
    unreadable::forget("artifact", &record.id);
    Ok(went)
}

/// The folder leaves the list with one rename, so a file that a program holds open on Windows is an error
/// and the item stays whole. A folder in which the user put other files stays with them; then the record
/// goes last.
fn remove_for_good(folder: &Path, record: &Record) -> std::io::Result<()> {
    let damaged = format!("{}.damaged", names::RECORD);
    let ours = |name: &str| [&record.file, VERSIONS, names::RECORD, &damaged].contains(&name);
    let mut others = false;
    for entry in std::fs::read_dir(folder)? {
        others |= !ours(&entry?.file_name().to_string_lossy());
    }
    if let (false, Some(root)) = (others, folder.parent()) {
        let part = part(root);
        std::fs::rename(folder, &part)?;
        // What cannot go now goes with the next `sweep` after a day
        let _ = std::fs::remove_dir_all(part);
        return Ok(());
    }
    absent(std::fs::remove_file(folder.join(&record.file)))?;
    absent(std::fs::remove_dir_all(folder.join(VERSIONS)))?;
    absent(std::fs::remove_file(folder.join(damaged)))?;
    absent(std::fs::remove_file(folder.join(names::RECORD)))
}
