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
pub mod lock;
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

/// Where a chat is made; only its id says it afterwards, and the id never changes. What the chat belongs to now
/// stands in its header, and nobody gets a right from the letters
#[derive(Debug, Clone, Copy, Default)]
pub struct MadeIn<'a> {
    /// None: Personal
    pub org: Option<&'a str>,
    pub project: bool,
    pub team: bool,
    pub assistant: bool,
}

impl MadeIn<'_> {
    /// `s` chat, `ps` of a project, `as` with the Assistant; in an organisation with an `o` before it, and `ots`
    /// of a team. An automation has `auto_` and `oauto_` (`automation/host/src/runs.rs`)
    fn prefix(self) -> &'static str {
        match (self.org.is_some_and(|org| !directory::is_personal_org(org)), self) {
            (false, Self { assistant: true, .. }) => "as",
            (true, Self { assistant: true, .. }) => "oas",
            (false, Self { project: true, .. }) => "ps",
            (true, Self { project: true, .. }) => "ops",
            (true, Self { team: true, .. }) => "ots",
            (true, _) => "os",
            (false, _) => "s",
        }
    }
}

/// Whether the chat was made with the Assistant of a user, which nobody else is given
pub fn is_assistant_chat(id: &str) -> bool {
    id.starts_with("as_") || id.starts_with("oas_")
}

/// The id of a new chat without project in Personal
pub fn new_session_id() -> String {
    new_session_id_in(MadeIn::default())
}

/// A new session id, made only by the Engine: `<where it is made>_<yyyymmdd>_<hhmmss>_<4 random lowercase letters or
/// digits>` (local time, so ids sort by start time; the random part keeps two sessions of the same second apart)
pub fn new_session_id_in(made: MadeIn) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let random = uuid::Uuid::new_v4();
    let tail: String = random.as_bytes()[..4].iter().map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char).collect();
    format!("{}_{}_{}", made.prefix(), chrono::Local::now().format("%Y%m%d_%H%M%S"), tail)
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

    #[test]
    fn a_new_id_says_where_the_chat_is_made() {
        use super::MadeIn;
        let id = |org, project, team, assistant| super::new_session_id_in(MadeIn { org, project, team, assistant }).split('_').next().unwrap_or_default().to_string();
        let (personal, org) = (Some("org_u_ann"), Some("org_7f3a91c2"));
        assert_eq!([id(None, false, false, false), id(personal, false, false, false), id(personal, true, false, false), id(personal, false, false, true)], ["s", "s", "ps", "as"]);
        assert_eq!([id(org, false, false, false), id(org, true, false, false), id(org, false, true, false), id(org, true, true, false), id(org, true, false, true)], ["os", "ops", "ots", "ops", "oas"]);
        assert!(super::is_assistant_chat("as_1") && super::is_assistant_chat("oas_1") && !super::is_assistant_chat("s_1"));
    }
}

#[cfg(test)]
pub(crate) mod test_home;
