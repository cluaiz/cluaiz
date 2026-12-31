//! Session memory on disk: each session's event log (what was said and done, in order), from which the
//! Chat Map (cards, indexes, recall) is built. JSON lines and plain files only; no database.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/
//!   sessions/<session>/events.jsonl            current segment (append-only)
//!   sessions/<session>/events-0001.jsonl.zst   closed segments
//!   sessions/<session>/session.json               header: title, project_id, created, updated, last_seq
//!   sessions/<session>/ledger.jsonl            what the Engine added to each turn (lifecycle::ledger)
//!   sessions/<session>/blobs/<sha256>          this session's large payloads and attachments
//!   sessions/<session>/kv/memory.*             this session's saved KV cache (runtime `session_kv` module; local only)
//!   sessions/<session>/checkpoints/            file checkpoints of an agent conversation (cmd agent)
//! ```
//!
//! One session, one folder: deleting a session deletes its folder.

pub mod activity;
pub mod agents;
pub mod backup;
pub mod app_index;
pub mod app_messages;
pub mod backends;
pub mod directory;
pub mod embeddings;
pub mod events;
pub mod external;
pub mod file_index;
pub mod notes;
pub(crate) mod prompt_overrides;
pub mod records;
pub mod store;
pub mod transcript;
pub mod unreadable;

pub use events::{Event, NewEvent};
pub use external::{is_external, register_external, store_for};
pub use store::{SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, JsonlStore, Page, ReadLog};

use std::path::PathBuf;

/// `<CLUAIZ_HOME>/memory`
pub fn memory_root() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().global_dir.join("memory")
}

/// The file a new content is written to before it takes the place of `path`. It carries the process id: two
/// programs on one home (the server and a command) never rename each other's file away
pub(crate) fn part_of(path: &std::path::Path) -> PathBuf {
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.part", std::process::id()));
    part.into()
}

/// Writes a record's file whole or not at all: a file beside it, on disk before the rename, so neither a stop nor a
/// power cut leaves half of it
pub(crate) fn write_whole(path: &std::path::Path, body: &[u8]) -> std::io::Result<()> {
    let part = part_of(path);
    let mut file = std::fs::File::create(&part)?;
    std::io::Write::write_all(&mut file, body)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(part, path)
}

/// A new session id, made only by the Engine: `s_<yyyymmdd>_<hhmmss>_<4 random lowercase letters or digits>`
/// (local time, so ids sort by start time; the random part keeps two sessions of the same second apart)
pub fn new_session_id() -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let random = uuid::Uuid::new_v4();
    let tail: String = random.as_bytes()[..4].iter().map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char).collect();
    format!("s_{}_{}", chrono::Local::now().format("%Y%m%d_%H%M%S"), tail)
}

/// Folder name for a session id: the id itself when it is a plain name, else its hash
pub fn session_stem(session_id: &str) -> String {
    cluaiz_core::session_stem(session_id)
}

/// Headers of every stored session across the configured stores (each session once, the newest header
/// wins), most recently updated first; `project` keeps one project's sessions
pub fn all_sessions(project: Option<&str>) -> Vec<SessionHeader> {
    all_sessions_matching(&SessionFilter { project_id: project.map(str::to_string), ..Default::default() })
}

/// `all_sessions` with every filter a store applies: project, parent session and kinds
pub fn all_sessions_matching(filter: &SessionFilter) -> Vec<SessionHeader> {
    let mut seen = std::collections::HashMap::<String, SessionHeader>::new();
    for rule in backends::config::all_rules() {
        let store = match backends::config::chain_of(&rule) {
            Ok(store) => store,
            Err(e) => {
                tracing::warn!("⚠️ [Memory] Store {} not listed: {:#}", rule.primary, e);
                continue;
            }
        };
        match store.list_sessions(filter) {
            Ok(headers) => {
                for header in headers {
                    match seen.get(&header.id) {
                        Some(old) if old.updated >= header.updated => {}
                        _ => {
                            seen.insert(header.id.clone(), header);
                        }
                    }
                }
            }
            Err(e) => tracing::warn!("⚠️ [Memory] Store {} not listed: {:#}", rule.primary, e),
        }
    }
    let mut sessions: Vec<SessionHeader> = seen.into_values().collect();
    sessions.sort_by(|a, b| b.updated.cmp(&a.updated));
    sessions
}

#[cfg(test)]
#[path = "test_saved_data.rs"]
mod saved_data;

#[cfg(test)]
mod id_tests {
    #[test]
    fn test_new_session_ids_have_the_engine_shape_and_differ() {
        let a = super::new_session_id();
        let b = super::new_session_id();
        assert_ne!(a, b);
        let parts: Vec<&str> = a.split('_').collect();
        assert_eq!(parts.len(), 4, "{a}");
        assert_eq!(parts[0], "s");
        assert!(parts[1].len() == 8 && parts[1].bytes().all(|c| c.is_ascii_digit()), "{a}");
        assert!(parts[2].len() == 6 && parts[2].bytes().all(|c| c.is_ascii_digit()), "{a}");
        assert!(parts[3].len() == 4 && parts[3].bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{a}");
        assert_eq!(super::session_stem(&a), a, "a new id is its own folder name");
    }
}

#[cfg(test)]
pub(crate) mod test_home;
