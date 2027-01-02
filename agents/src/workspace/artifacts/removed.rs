//! The saves of items that were deleted, one small file for each chat in `.removed/`. A window that is
//! still open saves again what it shows; without this list that would bring back what the user removed.
//!
//! What is remembered is the save (key and content), never the id: an item that comes back from the
//! bin of the system is an item as before, because its own record is looked at first.

use super::folder::{digest, write, Record, Seen};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const FOLDER: &str = ".removed";

#[derive(Default, Serialize, Deserialize)]
struct Saves {
    /// Digests, so that nothing of the content or the key is kept
    saves: BTreeSet<String>,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    later: cluaiz_core::Later,
}

fn file(root: &Path, session: &str) -> PathBuf {
    root.join(FOLDER).join(format!("{}.json", &digest(session.as_bytes())[..32]))
}

/// Of one user: another person's item with the same content is not touched by it
fn mark(user: &str, seen: &Seen) -> String {
    digest(format!("{user}\n{}\n{}\n{}", seen.session_id, seen.key, seen.sha256).as_bytes())[..32].to_string()
}

fn read(path: &Path) -> Saves {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Saves::default(),
        Err(error) => {
            tracing::warn!("The deleted saves of a chat cannot be read: {error}");
            return Saves::default();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        tracing::warn!("The deleted saves of a chat are damaged: {error}");
        Saves::default()
    })
}

/// Before the item goes, so that a stopped Engine leaves no gap between the two
pub(super) fn remember(root: &Path, user: &str, record: &Record) -> std::io::Result<()> {
    let mut chats: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for seen in &record.seen {
        chats.entry(&seen.session_id).or_default().push(mark(user, seen));
    }
    for (session, marks) in chats {
        let path = file(root, session);
        let mut saves = read(&path);
        saves.saves.extend(marks);
        std::fs::create_dir_all(root.join(FOLDER))?;
        write(&path, &cluaiz_core::later::saved(|| serde_json::to_vec(&saves))?)?;
    }
    Ok(())
}

pub(super) fn holds(root: &Path, user: &str, seen: &Seen) -> bool {
    read(&file(root, &seen.session_id)).saves.contains(&mark(user, seen))
}

/// A chat that is gone saves nothing any more
pub fn forget(session: &str) {
    for root in super::roots() { let _ = std::fs::remove_file(file(&root, session)); }
}
