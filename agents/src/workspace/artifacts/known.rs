//! The records of a place as they were last read. A list looks at every record; opening a file is the
//! slow part of that, on Windows above all, so a file that did not change is not opened again.
//! The folders stay the list: which of them exist, and whether a record changed, is asked every time.

use super::folder::{self, Record};
use super::names;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// A file written this short ago may be written again within the same tick of the file system's clock
/// (2 s on FAT), so it is not known yet
const SETTLED: Duration = Duration::from_secs(3);
/// Larger records are read each time, so that they do not fill the RAM
const MAX_BYTES: u64 = 64 * 1024;

type Records = HashMap<String, (Stamp, Arc<Record>)>;

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Arc<Records>>>> = LazyLock::new(Mutex::default);

fn known() -> MutexGuard<'static, HashMap<PathBuf, Arc<Records>>> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What is another one after the file was written, replaced or copied over
#[derive(Clone, PartialEq)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    /// Linux and macOS: inode and time of the last change of any kind. Windows: time of creation.
    file: (u64, i64, i64),
}

impl Stamp {
    fn of(folder: &Path) -> Option<Self> {
        let data = std::fs::metadata(folder.join(names::RECORD)).ok()?;
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::MetadataExt;
            (data.ino(), data.ctime(), data.ctime_nsec())
        };
        #[cfg(windows)]
        let file = (std::os::windows::fs::MetadataExt::creation_time(&data), 0, 0);
        Some(Self { size: data.len(), modified: data.modified().ok()?, file })
    }

    fn settled(&self) -> bool {
        self.size <= MAX_BYTES && self.modified.elapsed().is_ok_and(|age| age > SETTLED)
    }
}

/// The records of these folders of a place; a folder without one is left out
pub(super) fn records(place: &Path, folders: Vec<(String, PathBuf)>) -> Vec<(String, PathBuf, Record)> {
    let before = known().get(place).cloned().unwrap_or_default();
    let mut now = Records::new();
    let mut found = Vec::with_capacity(folders.len());
    for (name, path) in folders {
        // Asked before the file is read: what is written after that has another stamp
        let stamp = Stamp::of(&path);
        let same = before.get(&name).filter(|(old, _)| Some(old) == stamp.as_ref()).map(|(_, record)| record.clone());
        let Some(record) = same.or_else(|| folder::read(&path).map(Arc::new)) else { continue };
        found.push((name.clone(), path, Record::clone(&record)));
        // A record without an id was put together from the other files, which have no stamp here
        if let Some(stamp) = stamp.filter(|stamp| stamp.settled() && !record.id.is_empty()) {
            now.insert(name, (stamp, record));
        }
    }
    if now.is_empty() {
        known().remove(place);
    } else {
        known().insert(place.to_path_buf(), Arc::new(now));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, Result};

    fn write(place: &Path, name: &str, title: &str, age: u64) -> Result<PathBuf> {
        let folder = place.join(name);
        std::fs::create_dir_all(&folder)?;
        let version = serde_json::json!({ "number": 1, "created": "", "size": 1, "extension": "md", "sha256": "", "session_id": null, "message_id": null });
        let record = serde_json::json!({ "id": name, "title": title, "type": "document", "file": "a.md", "chat_title": "", "project_id": null, "folder": name, "created": "",
            "updated": "", "starred": false, "pinned": false, "deleted": null, "versions": [version], "seen": [] });
        let path = folder.join(names::RECORD);
        std::fs::write(&path, record.to_string())?;
        std::fs::File::options().write(true).open(&path)?.set_modified(SystemTime::now() - Duration::from_secs(age))?;
        Ok(folder)
    }

    fn titles(place: &Path) -> Vec<String> {
        let mut folders: Vec<(String, PathBuf)> = std::fs::read_dir(place).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.path())).collect();
        folders.sort();
        records(place, folders).into_iter().map(|(.., record)| record.title).collect()
    }

    fn kept(place: &Path) -> usize {
        known().get(place).map_or(0, |records| records.len())
    }

    #[test]
    fn a_change_from_outside_is_seen_and_an_unchanged_record_is_not_read_again() -> Result<()> {
        let home = std::env::temp_dir().join(format!("cluaiz-known-{}", uuid::Uuid::new_v4().simple()));
        let place = &home.join("artifacts");
        write(place, "a", "one", 100)?;
        write(place, "b", "two", 0)?;
        assert_eq!(titles(place), ["one", "two"]);
        assert_eq!(kept(place), 1, "one just written may change within the same tick");
        // The same record object: the file was not read again
        let object = || known().get(place).and_then(|records| records.get("a").map(|(_, record)| Arc::as_ptr(record) as usize)).context("a");
        let first = object()?;
        assert_eq!(titles(place), ["one", "two"]);
        assert_eq!(object()?, first);
        // By hand: the same size, also one that looks older, and a file moved over it
        write(place, "a", "six", 50)?;
        assert_eq!(titles(place), ["six", "two"]);
        write(place, "a", "ten", 5000)?;
        assert_eq!(titles(place), ["ten", "two"]);
        let other = write(&home, "other", "red", 4000)?;
        std::fs::rename(other.join(names::RECORD), place.join("a").join(names::RECORD))?;
        assert_eq!(titles(place), ["red", "two"]);
        // Damaged, and removed
        std::fs::write(place.join("a").join(names::RECORD), "{")?;
        std::fs::File::options().write(true).open(place.join("a").join(names::RECORD))?.set_modified(SystemTime::now() - Duration::from_secs(300))?;
        std::fs::write(place.join("a").join("found.md"), "x")?;
        assert_eq!(titles(place), ["found", "two"]);
        std::fs::rename(place.join("a").join("found.md"), place.join("a").join("renamed.md"))?;
        assert_eq!(titles(place), ["renamed", "two"]);
        std::fs::remove_dir_all(place.join("a"))?;
        std::fs::remove_dir_all(place.join("b"))?;
        assert!(titles(place).is_empty());
        assert_eq!(kept(place), 0);
        std::fs::remove_dir_all(home)?;
        Ok(())
    }
}
