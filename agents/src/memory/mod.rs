//! Chat memory on disk: each chat's event log (what was said and done, in order), from which the
//! Chat Map (cards, indexes, recall) is built. JSON lines and plain files only; no database.
//!
//! ```text
//! <CLUAIZ_HOME>/memory/
//!   chats/<chat>/events.jsonl            current segment (append-only)
//!   chats/<chat>/events-0001.jsonl.zst   closed segments
//!   chats/<chat>/chat.json               header: title, project_id, created, updated, last_seq
//!   chats/<chat>/ledger.json             what the Engine added to each turn (lifecycle::ledger)
//!   blobs/<sha256[0..2]>/<sha256>        large payloads (tool outputs over 8 KB)
//! ```

pub mod app_messages;
pub mod backends;
pub mod events;
pub mod external;
pub mod notes;
pub mod records;
pub mod store;
pub mod transcript;
pub mod vectors;

pub use events::{Event, NewEvent};
pub use external::{is_external, register_external, store_for};
pub use store::{ChatFilter, ChatHeader, DeleteReport, EventStore, HeaderChange, JsonlStore, Page, ReadLog};

use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// `<CLUAIZ_HOME>/memory`
pub fn memory_root() -> PathBuf {
    cluaiz_core::EnvironmentManager::current().global_dir.join("memory")
}

/// Folder name for a chat id: the id itself when it is a plain name, else its hash
pub fn chat_stem(chat_id: &str) -> String {
    let plain = !chat_id.is_empty()
        && chat_id.len() <= 64
        && chat_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if plain {
        return chat_id.to_owned();
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    chat_id.hash(&mut hasher);
    format!("chat-{:016x}", hasher.finish())
}

/// Headers of every stored chat across the configured stores (each chat once, the newest header
/// wins), most recently updated first; `project` keeps one project's chats
pub fn all_chats(project: Option<&str>) -> Vec<ChatHeader> {
    let filter = ChatFilter { project_id: project.map(str::to_string) };
    let mut seen = std::collections::HashMap::<String, ChatHeader>::new();
    for rule in backends::config::all_rules() {
        let store = match backends::config::chain_of(&rule) {
            Ok(store) => store,
            Err(e) => {
                tracing::warn!("⚠️ [Memory] Store {} not listed: {:#}", rule.primary, e);
                continue;
            }
        };
        match store.list_chats(&filter) {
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
    let mut chats: Vec<ChatHeader> = seen.into_values().collect();
    chats.sort_by(|a, b| b.updated.cmp(&a.updated));
    chats
}
