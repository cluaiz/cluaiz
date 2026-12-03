//! Session memory on disk: each session's event log (what was said and done, in order), from which the
//! Chat Map (cards, indexes, recall) is built. JSON lines and plain files only; no database.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/
//!   sessions/<session>/events.jsonl            current segment (append-only)
//!   sessions/<session>/events-0001.jsonl.zst   closed segments
//!   sessions/<session>/session.json               header: title, project_id, created, updated, last_seq
//!   sessions/<session>/ledger.json             what the Engine added to each turn (lifecycle::ledger)
//!   sessions/<session>/blobs/<sha256>          this session's large payloads and attachments
//!   sessions/<session>/kv/memory.*             this session's saved KV cache (runtime chat_memory; local only)
//!   sessions/<session>/checkpoints/            file checkpoints of an agent conversation (cmd agent)
//! ```
//!
//! One session, one folder: deleting a session deletes its folder.

pub mod activity;
pub mod agents;
pub mod app_messages;
pub mod backends;
pub mod directory;
pub mod events;
pub mod external;
pub mod notes;
pub mod records;
pub mod store;
pub mod transcript;
pub mod vectors;

pub use events::{Event, NewEvent};
pub use external::{is_external, register_external, store_for};
pub use store::{SessionFilter, SessionHeader, DeleteReport, EventStore, HeaderChange, JsonlStore, Page, ReadLog};

use std::path::PathBuf;

/// `<CLUAIZ_HOME>/memory`
pub fn memory_root() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().global_dir.join("memory")
}

/// Folder name for a session id: the id itself when it is a plain name, else its hash
pub fn session_stem(session_id: &str) -> String {
    cluaiz_core::session_stem(session_id)
}

/// Headers of every stored session across the configured stores (each session once, the newest header
/// wins), most recently updated first; `project` keeps one project's sessions
pub fn all_sessions(project: Option<&str>) -> Vec<SessionHeader> {
    let filter = SessionFilter { project_id: project.map(str::to_string) };
    let mut seen = std::collections::HashMap::<String, SessionHeader>::new();
    for rule in backends::config::all_rules() {
        let store = match backends::config::chain_of(&rule) {
            Ok(store) => store,
            Err(e) => {
                tracing::warn!("⚠️ [Memory] Store {} not listed: {:#}", rule.primary, e);
                continue;
            }
        };
        match store.list_sessions(&filter) {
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
