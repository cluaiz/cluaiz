//! What the Engine added to each turn of a chat, so the next request renders the earlier turns
//! exactly as the model saw them.
//!
//! The App sends the conversation back as plain text: the user's messages without the tool
//! hints the Engine put in front of them, and the answers without the tool calls made on the
//! way. Rendering them that way would change the earlier turns, so the KV cache could not be
//! reused and the model would forget which tools it loaded and what they returned. The ledger
//! keeps, per user message, the hint block and the tool steps of that turn; the next request
//! puts them back in the same place. Loaded tools therefore stay where they were loaded instead
//! of moving into the system prompt.
//!
//! Kept in RAM and saved per chat to `<CLUAIZ_HOME>/memory/sessions/<session>/ledger.jsonl`, together
//! with the chat's tool bindings, so a restart renders the same prompt.
//!
//! The file is append-only, like the event log: a `put` appends only what changed since the last one
//! (`turns`: the turns from the first one that differs; `fields`: bindings, notes, project items and
//! automations when they changed). Reading replays the lines over the last `snapshot` line. When the
//! file would pass [`SNAPSHOT_BYTES`], the whole ledger is written as one snapshot to a new file that
//! replaces the old one by rename. A line cut by a crash is skipped. Run 101 measured the old
//! whole-file rewrite at 474 ms per turn at 100,000 turns (75.4 MB).

use super::session_map::SessionToolBinding;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

/// One tool step of a turn: the model's call and what it got back
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecordedStep {
    /// `<tool_call>…</tool_call>` as the model wrote it
    pub call_xml: String,
    /// Function or tool name, used when the result is rendered as a `<tool_response>`
    pub name: String,
    pub result: String,
}

impl RecordedStep {
    /// The tool this step loaded (a `load_tool` call, or a call by the tool's id that loaded it)
    pub fn loaded_tool(&self) -> Option<String> {
        if !self.result.starts_with("Loaded tool") && !self.result.contains("It is loaded now") {
            return None;
        }
        loaded_tool_id(&self.call_xml)
    }
}

/// What the Engine added to one user message's turn
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TurnRecord {
    /// Identifies the user message: hash of its text and which occurrence of that text it is
    pub key: String,
    /// Text put in front of the user's message (the tool hint), empty if none
    #[serde(default)]
    pub block: String,
    #[serde(default)]
    pub steps: Vec<RecordedStep>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ChatLedger {
    /// Shared, so copying the ledger for a request copies pointers, not every turn (written as
    /// plain records: serde's `rc` feature)
    #[serde(default)]
    pub turns: Vec<Arc<TurnRecord>>,
    /// The chat's tool bindings when last saved (restored after a restart)
    #[serde(default)]
    pub bindings: Vec<SessionToolBinding>,
    /// Pinned notes put in this chat's system prompt (chosen when the chat starts, so the system
    /// prompt stays the same; notes pinned later travel with the message they arrive in)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<String>>,
    /// The project's items (`kind:name`) this chat already got whole: sent with a message or read
    /// with `read_item` (cleared when a compaction may have removed them)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_sent: Vec<String>,
    /// Saved automations offered in this chat (`automation.name`), in the order they were first offered. They
    /// stay offered: a model's template writes its functions into the system prompt, and a list
    /// that changed with each message would make every turn process the whole prompt again
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offered_automations: Vec<String>,
}

/// A chat's ledger in RAM, with the size of its file (what the next append adds to)
#[derive(Default)]
struct Kept {
    ledger: ChatLedger,
    file_bytes: u64,
    /// Size of the snapshot line the file starts with
    snapshot_bytes: u64,
}

static LEDGERS: LazyLock<Mutex<HashMap<String, Kept>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The ledger is written again as one snapshot when appending would make the file larger than this
/// (the size of an event log segment) and larger than twice its last snapshot, so a large ledger is
/// not rewritten on every turn (the rewrites cost about one extra write of the ledger in total)
pub const SNAPSHOT_BYTES: u64 = 8 * 1024 * 1024;

/// One line of `ledger.jsonl`
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Line {
    /// The whole ledger
    Snapshot { ledger: ChatLedger },
    /// Turns from position `at` on are these (the ones after them are gone)
    Turns { at: usize, turns: Vec<Arc<TurnRecord>> },
    /// The fields other than the turns
    Fields {
        bindings: Vec<SessionToolBinding>,
        #[serde(default)]
        notes: Option<Vec<String>>,
        #[serde(default)]
        project_sent: Vec<String>,
        #[serde(default)]
        offered_automations: Vec<String>,
    },
}

/// The lines that turn `old` into `new`
fn changes(old: &ChatLedger, new: &ChatLedger) -> Vec<Line> {
    let mut lines = Vec::new();
    let same = old.turns.iter().zip(&new.turns).take_while(|(a, b)| Arc::ptr_eq(a, b) || a == b).count();
    if same < old.turns.len() || same < new.turns.len() {
        lines.push(Line::Turns { at: same, turns: new.turns[same..].to_vec() });
    }
    if old.bindings != new.bindings || old.notes != new.notes || old.project_sent != new.project_sent || old.offered_automations != new.offered_automations {
        lines.push(Line::Fields {
            bindings: new.bindings.clone(),
            notes: new.notes.clone(),
            project_sent: new.project_sent.clone(),
            offered_automations: new.offered_automations.clone(),
        });
    }
    lines
}

fn encode(lines: &[Line]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in lines {
        if let Ok(mut json) = serde_json::to_vec(line) {
            bytes.append(&mut json);
            bytes.push(b'\n');
        }
    }
    bytes
}

/// The ledger a file holds: the last snapshot with the lines after it applied; a line that does not
/// parse (cut by a crash) is skipped
fn replay(data: &[u8]) -> ChatLedger {
    let mut ledger = ChatLedger::default();
    for raw in data.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        match serde_json::from_slice::<Line>(raw) {
            Ok(Line::Snapshot { ledger: whole }) => ledger = whole,
            Ok(Line::Turns { at, turns }) => {
                ledger.turns.truncate(at);
                ledger.turns.extend(turns);
            }
            Ok(Line::Fields { bindings, notes, project_sent, offered_automations }) => {
                ledger.bindings = bindings;
                ledger.notes = notes;
                ledger.project_sent = project_sent;
                ledger.offered_automations = offered_automations;
            }
            Err(e) => tracing::warn!("⚠️ [Ledger] A line of {} bytes was skipped: {}", raw.len(), e),
        }
    }
    ledger
}

fn load(chat_id: &str) -> Kept {
    match std::fs::read(ledger_path(chat_id)) {
        Ok(data) => {
            let snapshot_bytes = data.iter().position(|&b| b == b'\n').map_or(data.len(), |end| end + 1) as u64;
            Kept { ledger: replay(&data), file_bytes: data.len() as u64, snapshot_bytes }
        }
        Err(_) => Kept::default(),
    }
}

/// Writes the whole ledger as one snapshot into a new file that replaces the old one
fn write_snapshot(path: &std::path::Path, ledger: &ChatLedger) -> std::io::Result<u64> {
    let bytes = encode(&[Line::Snapshot { ledger: ledger.clone() }]);
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(bytes.len() as u64)
}

/// Key of a user message: its text and how many earlier user messages had the same text
pub fn turn_key(text: &str, occurrence: usize) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.trim().hash(&mut hasher);
    format!("{:016x}:{}", hasher.finish(), occurrence)
}

fn ledger_path(chat_id: &str) -> PathBuf {
    crate::memory::memory_root().join("sessions").join(crate::memory::session_stem(chat_id)).join("ledger.jsonl")
}

impl ChatLedger {
    /// The chat's ledger (from RAM, else from disk, else empty)
    pub fn get(chat_id: &str) -> ChatLedger {
        let mut ledgers = LEDGERS.lock().unwrap_or_else(|e| e.into_inner());
        ledgers.entry(chat_id.to_string()).or_insert_with(|| load(chat_id)).ledger.clone()
    }

    /// Replaces the chat's ledger in RAM, and appends what changed to its file
    pub fn put(chat_id: &str, ledger: ChatLedger) {
        let mut ledgers = LEDGERS.lock().unwrap_or_else(|e| e.into_inner());
        // A chat the app keeps (external storage) stays in RAM only
        if crate::memory::is_external(chat_id) {
            ledgers.insert(chat_id.to_string(), Kept { ledger, ..Default::default() });
            return;
        }
        let kept = ledgers.entry(chat_id.to_string()).or_insert_with(|| load(chat_id));
        let lines = changes(&kept.ledger, &ledger);
        if lines.is_empty() {
            return;
        }
        let path = ledger_path(chat_id);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let bytes = encode(&lines);
        let grown = kept.file_bytes + bytes.len() as u64;
        let written = if kept.file_bytes == 0 || (grown > SNAPSHOT_BYTES && grown > 2 * kept.snapshot_bytes) {
            write_snapshot(&path, &ledger).inspect(|size| kept.snapshot_bytes = *size)
        } else {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(&path).and_then(|mut f| f.write_all(&bytes)).map(|_| kept.file_bytes + bytes.len() as u64)
        };
        match written {
            Ok(size) => kept.file_bytes = size,
            Err(e) => tracing::warn!("⚠️ [Ledger] Could not save {:?}: {}", path, e),
        }
        kept.ledger = ledger;
    }

    /// Forgets the chat entirely (RAM and disk)
    pub fn delete(chat_id: &str) {
        LEDGERS.lock().unwrap_or_else(|e| e.into_inner()).remove(chat_id);
        if let Some(dir) = ledger_path(chat_id).parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    pub fn record(&self, key: &str) -> Option<&TurnRecord> {
        self.turns.iter().find(|turn| turn.key == key).map(|turn| &**turn)
    }

    /// Stores what the Engine added to a turn (replacing an earlier record of the same message)
    pub fn set_turn(&mut self, record: TurnRecord) {
        self.turns.retain(|turn| turn.key != record.key);
        if !record.block.is_empty() || !record.steps.is_empty() {
            self.turns.push(Arc::new(record));
        }
    }

    /// Replaces the recorded loads of `tool_id` with a short note (the model unloaded it).
    /// Returns true when something changed.
    pub fn tombstone(&mut self, tool_id: &str) -> bool {
        let mut changed = false;
        let unloads = |step: &RecordedStep| step.loaded_tool().is_some_and(|id| id.eq_ignore_ascii_case(tool_id.trim()));
        for turn in self.turns.iter_mut().filter(|turn| turn.steps.iter().any(unloads)) {
            for step in Arc::make_mut(turn).steps.iter_mut().filter(|step| unloads(step)) {
                step.result = format!("[Tool '{}' was unloaded.]", tool_id.trim());
                changed = true;
            }
        }
        changed
    }
}

/// The tool a recorded `load_tool` call (or a call by the tool's id) loaded
fn loaded_tool_id(call_xml: &str) -> Option<String> {
    let call: serde_json::Value = serde_json::from_str(
        call_xml.trim().trim_start_matches("<tool_call>").trim_end_matches("</tool_call>").trim(),
    )
    .ok()?;
    let name = call.get("name").and_then(|n| n.as_str())?;
    if name == crate::tool_search::LOAD_TOOL_NAME {
        call.pointer("/arguments/id").and_then(|id| id.as_str()).map(|id| id.trim().to_string())
    } else {
        Some(name.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(call: &str, result: &str) -> RecordedStep {
        RecordedStep { call_xml: format!("<tool_call>\n{}\n</tool_call>", call), name: "x".into(), result: result.into() }
    }

    #[test]
    fn test_turn_keys_tell_repeated_messages_apart() {
        assert_ne!(turn_key("ok", 0), turn_key("ok", 1));
        assert_eq!(turn_key(" ok ", 0), turn_key("ok", 0));
    }

    #[test]
    fn test_unloaded_tools_become_notes() {
        let mut ledger = ChatLedger::default();
        ledger.set_turn(TurnRecord {
            key: "a".into(),
            block: "<tools_hint>…</tools_hint>".into(),
            steps: vec![
                step(r#"{"name": "load_tool", "arguments": {"id": "filesystem"}}"#, "Loaded tool 'filesystem' (mcp)."),
                step(r#"{"name": "read_text_file", "arguments": {"path": "a.txt"}}"#, "hello"),
            ],
        });
        assert!(!ledger.tombstone("git"));
        assert!(ledger.tombstone("FileSystem"));
        assert_eq!(ledger.turns[0].steps[0].result, "[Tool 'FileSystem' was unloaded.]");
        assert_eq!(ledger.turns[0].steps[1].result, "hello");
        assert!(!ledger.tombstone("filesystem"));
    }

    /// What one turn costs as a chat's ledger grows: `get`, `set_turn` and `put` (only the change is
    /// appended; a snapshot is written when the file passes SNAPSHOT_BYTES). Each turn has a tool hint and one tool step, like a chat that uses tools
    /// on every message. Run alone with an isolated home:
    /// CLUAIZ_HOME=<temp> cargo test -p cluaiz-agents --lib lifecycle::ledger::tests::test_ledger_turn_cost_as_it_grows -- --ignored --nocapture
    #[test]
    #[ignore]
    fn test_ledger_turn_cost_as_it_grows() {
        let chat = format!("s_ledger_scale_{}", uuid::Uuid::new_v4().simple());
        let record = |i: usize| TurnRecord {
            key: turn_key(&format!("user message {i}"), 0),
            block: format!("<tools_hint>web_search, read_file, write_file: tools for turn {i}</tools_hint>"),
            steps: vec![step(r#"{"name": "web_search", "arguments": {"query": "weather today"}}"#, &"result words ".repeat(30))],
        };
        let mut ledger = ChatLedger::default();
        let mut done = 0;
        for target in [1_000usize, 10_000, 50_000, 100_000] {
            while done < target - 1 {
                ledger.set_turn(record(done));
                done += 1;
            }
            ChatLedger::put(&chat, ledger.clone());
            let t = std::time::Instant::now();
            let mut current = ChatLedger::get(&chat);
            current.set_turn(record(done));
            ChatLedger::put(&chat, current.clone());
            let turn_ms = t.elapsed().as_secs_f64() * 1000.0;
            done += 1;
            ledger = current;
            LEDGERS.lock().unwrap().remove(&chat);
            let t = std::time::Instant::now();
            let loaded = ChatLedger::get(&chat);
            let load_ms = t.elapsed().as_secs_f64() * 1000.0;
            let bytes = std::fs::metadata(ledger_path(&chat)).unwrap().len();
            eprintln!("{target} turns: ledger.jsonl {:.1} MB, one turn (get + set_turn + put) {turn_ms:.1} ms, first read after a restart {load_ms:.1} ms", bytes as f64 / 1e6);
            assert_eq!(loaded.turns.len(), target);
        }
        ChatLedger::delete(&chat);
    }

    /// The ledger read back from the file is the ledger that was put, after every kind of change, so
    /// the prompt rendered from it after a restart is the same
    #[test]
    fn test_the_file_gives_back_the_same_ledger_after_every_change() {
        let chat = format!("s_ledger_replay_{}", uuid::Uuid::new_v4().simple());
        let record = |key: &str, result: &str| TurnRecord {
            key: key.into(),
            block: format!("<tools_hint>{key}</tools_hint>"),
            steps: vec![step(r#"{"name": "load_tool", "arguments": {"id": "filesystem"}}"#, result)],
        };
        let check = |ledger: &ChatLedger| {
            LEDGERS.lock().unwrap().remove(&chat);
            assert_eq!(&ChatLedger::get(&chat), ledger);
        };
        let mut ledger = ChatLedger::default();
        for i in 0..5 {
            ledger.set_turn(record(&format!("k{i}"), "Loaded tool 'filesystem' (mcp)."));
            ChatLedger::put(&chat, ledger.clone());
            check(&ledger);
        }
        // A turn sent again moves to the end; an unloaded tool changes earlier turns in place
        ledger.set_turn(record("k1", "again"));
        ChatLedger::put(&chat, ledger.clone());
        check(&ledger);
        assert!(ledger.tombstone("filesystem"));
        ChatLedger::put(&chat, ledger.clone());
        check(&ledger);
        // Fields, and a compaction that drops turns
        ledger.notes = Some(vec!["pinned".into()]);
        ledger.project_sent = vec!["doc:a".into()];
        ledger.offered_automations = vec!["daily".into()];
        ChatLedger::put(&chat, ledger.clone());
        check(&ledger);
        ledger.turns.truncate(2);
        ChatLedger::put(&chat, ledger.clone());
        check(&ledger);
        // Only changes were appended: one snapshot line, then one line per change
        let text = std::fs::read_to_string(ledger_path(&chat)).unwrap();
        assert!(text.lines().next().unwrap().starts_with(r#"{"op":"snapshot""#));
        assert_eq!(text.lines().count(), 9);
        // A line cut by a crash is skipped; the lines before it hold
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(ledger_path(&chat)).unwrap().write_all(br#"{"op":"turns","at":0,"tu"#).unwrap();
        check(&ledger);
        ChatLedger::delete(&chat);
    }

    #[test]
    fn test_a_large_file_is_written_again_as_one_snapshot() {
        let chat = format!("s_ledger_snapshot_{}", uuid::Uuid::new_v4().simple());
        let mut ledger = ChatLedger::default();
        let big = "r".repeat(1024 * 1024);
        for i in 0..12 {
            ledger.set_turn(TurnRecord { key: format!("k{i}"), block: String::new(), steps: vec![step("{}", &big)] });
            ChatLedger::put(&chat, ledger.clone());
        }
        let size = std::fs::metadata(ledger_path(&chat)).unwrap().len();
        let whole = serde_json::to_vec(&ledger).unwrap().len() as u64;
        assert!(size < whole * 2 + 1024, "file {size} bytes, ledger {whole} bytes");
        LEDGERS.lock().unwrap().remove(&chat);
        assert_eq!(ChatLedger::get(&chat), ledger);
        ChatLedger::delete(&chat);
    }

    /// The line the one-off move script writes for an old ledger.json (run 102 scripts/migrate_ledger_jsonl.py)
    #[test]
    fn test_the_move_scripts_snapshot_line_reads() {
        let line = br#"{"op":"snapshot","ledger":{"turns":[{"key":"k:0","block":"b","steps":[]}],"bindings":[]}}"#;
        let ledger = replay(line);
        assert_eq!(ledger.turns.len(), 1);
        assert_eq!(ledger.turns[0].block, "b");
    }

    #[test]
    fn test_empty_turns_are_not_kept() {
        let mut ledger = ChatLedger::default();
        ledger.set_turn(TurnRecord { key: "a".into(), ..Default::default() });
        assert!(ledger.turns.is_empty());
    }
}
