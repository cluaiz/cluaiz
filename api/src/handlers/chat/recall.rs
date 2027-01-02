//! Auto-recall: when the prompt does not show part of the chat (old turns dropped to fit, or
//! `history_mode` adaptive / none), the earlier messages that fit the current message come back
//! as a short record in front of it. A chat whose whole history is in the prompt pays nothing.
//!
//! The Chat Map (cards and index) of up to 4 chats is kept in RAM and rebuilt from the chat's
//! event log when the log has grown.

use cluaiz_context::memory::{
    active_task, build_cards, episodes, expand, recall, tasks, Card, CardIndex, Episode, EpisodeRules, EpisodeSummary, MessageIn, Task, TaskUpdate, Window,
};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Chats whose Chat Map stays in RAM (least recently used dropped first)
const HOT_CHATS: usize = 4;
/// Most messages recalled for one request
const MAX_HITS: usize = 3;
/// Linked messages that may come along with the recalled ones
const MAX_LINKED: usize = 2;
/// Most earlier topics (episodes) outlined with recalled messages
const MAX_OUTLINE: usize = 3;
/// Longest piece of one recalled message
const MAX_SNIPPET_CHARS: usize = 400;
/// Longest piece of one tool result recalled at `tool_only` level
const MAX_STEP_CHARS: usize = 1200;
/// Tool output text searched per answer
const MAX_TOOL_TEXT_CHARS: usize = 2000;

/// Each answer's tool steps: (tool, result text)
type Steps = std::collections::HashMap<u64, Vec<(String, String)>>;

/// One chat's Chat Map
pub struct ChatMap {
    /// Size of the event log it was built from
    version: u64,
    pub cards: Vec<Card>,
    pub index: CardIndex,
    /// Text of each card's message (same order as `cards`)
    texts: Vec<String>,
    /// Stretches of the chat about one thing, by rules
    pub episodes: Vec<Episode>,
    /// Work over several turns: implicit (rules) and the model's own (`task_update`)
    pub tasks: Vec<Task>,
    /// Each answer's tool steps, for recall at `tool_only` level
    steps: Steps,
}

mod cache;
mod log;
#[cfg(test)]
mod interruption_tests;

use cache::chat_map_uncached;
pub use cache::{chat_map, chat_map_hot, forget, refresh_later};

impl ChatMap {
    /// Text of the message behind card `index`
    pub fn text(&self, index: usize) -> &str {
        &self.texts[index]
    }

    /// The tool steps behind a recalled message (an answer's own, or for a question the answer
    /// after it) at `tool_only` level, each run once
    /// The newest user message: the one being answered
    fn asking(&self) -> HashSet<u64> {
        self.cards.iter().rev().find(|c| c.role == "user").map(|c| c.pos).into_iter().collect()
    }

    /// Whether the chat has nothing before the message being answered (only acknowledgements)
    fn only_this_message(&self) -> bool {
        let asking = self.asking();
        self.cards.iter().all(|c| asking.contains(&c.pos) || c.trivial)
    }

    /// Position of the answer whose tool steps belong to `card` (its own, or the answer to it)
    fn steps_at(&self, card: &Card) -> Option<u64> {
        // A follow-up user message may itself own interrupted work.
        let has_steps = |pos| self.steps.get(&pos).is_some_and(|s| !s.is_empty());
        if has_steps(card.pos) {
            return Some(card.pos);
        }
        let next = card.pos.checked_add(1)?;
        if card.role != "user" || !has_steps(next) {
            return None;
        }
        let index = self.cards.binary_search_by_key(&next, |c| c.pos).ok()?;
        (self.cards[index].role == "assistant").then_some(next)
    }

    /// Whether the hit matched on what its tools returned rather than on the message itself
    /// ("ZEBRA-7781 kis run me aaya?" finds a run whose output printed it): such a hit is shown
    /// at `tool_only` level. Read from the match, not from words of the question.
    fn matched_tool_output(&self, hit: &cluaiz_context::memory::Hit) -> bool {
        let card = &self.cards[hit.card];
        let Some(pos) = self.steps_at(card) else { return false };
        let message: HashSet<String> = cluaiz_context::analyze::terms(&self.texts[hit.card]).into_iter().collect();
        let output: HashSet<String> = self.steps[&pos].iter().flat_map(|(_, result)| cluaiz_context::analyze::terms(result)).collect();
        let raw = self.steps[&pos].iter().map(|(_, result)| result.to_lowercase()).collect::<Vec<_>>().join(" ");
        hit.why.iter().any(|w| !message.contains(w) && (output.contains(w) || raw.contains(&w.to_lowercase())))
    }

    fn tool_only_line(&self, card: &Card, shown: &mut HashSet<u64>) -> Option<String> {
        let pos = self.steps_at(card)?;
        if !shown.insert(pos) {
            return None;
        }
        let mut line = record_line(card, "").trim_end().to_string();
        for (tool, result) in &self.steps[&pos] {
            let mut text: String = result.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.chars().count() > MAX_STEP_CHARS {
                text = text.chars().take(MAX_STEP_CHARS).collect::<String>() + "…";
            }
            line.push_str(&format!("\n  {tool} returned: {text}"));
        }
        Some(line)
    }
}

/// Meta-tool: search the chat's earlier messages
pub const RECALL_TOOL: &str = "recall";
/// Meta-tool: one earlier message in full
pub const OPEN_MEMORY_TOOL: &str = "open_memory";
/// Most characters `open_memory` returns
const MAX_OPEN_CHARS: usize = 4000;

/// Meta-tool: keep the current task's goal, stage and checkpoint
pub const TASK_UPDATE_TOOL: &str = "task_update";
/// Meta-tool: keep a fact or preference as a durable note
pub const REMEMBER_TOOL: &str = "remember";
/// Meta-tool: forget a note that is wrong or no longer holds
pub const FORGET_TOOL: &str = "forget";
/// Notes shown to the model as "maybe the same thing" before it saves one
const SIMILAR_SHOWN: usize = 3;

pub fn is_memory_tool(name: &str) -> bool {
    matches!(name, RECALL_TOOL | OPEN_MEMORY_TOOL | TASK_UPDATE_TOOL | REMEMBER_TOOL | FORGET_TOOL)
}

/// Schema of `remember`
pub fn remember_schema() -> Value {
    json!({"type": "function", "function": {
        "name": REMEMBER_TOOL,
        "description": "Keep a fact or preference the user wants remembered beyond this chat, as one short sentence. When it may repeat a note that is there, the result shows that note.",
        "parameters": {"type": "object", "properties": {
            "text": {"type": "string"},
            "scope": {"type": "string", "enum": ["workspace", "global"], "description": "workspace (default): this project; global: every chat"},
            "replaces": {"type": "string", "description": "The id of the note (like n:4) this one corrects or updates, or \"none\" when it is a separate fact"},
            "kind": {"type": "string", "enum": ["preference", "fact", "person", "instruction", "other"]}
        }, "required": ["text"]}
    }})
}

/// Schema of `forget` (offered with `remember` when the model may change notes)
pub fn forget_schema() -> Value {
    json!({"type": "function", "function": {
        "name": FORGET_TOOL,
        "description": "Forget a note that is wrong or no longer holds, by its id (like n:4). To change a note, use remember with replaces instead.",
        "parameters": {"type": "object", "properties": {
            "id": {"type": "string"}
        }, "required": ["id"]}
    }})
}


/// Notes for a chat: the pinned ones, and the live ones that fit the message (at most
/// `notes_max`): by meaning with an embedding model (`notes_recall_pct`), and by words (two shared
/// words, or a third of a short note's words), most alike first. Only notes `asked_by`, the caller the
/// answer is for, may open; `user` is the person of an app.
#[allow(clippy::too_many_arguments)]
pub async fn notes_for(
    state: &crate::AppState,
    policy: &cluaiz_context::Policy,
    user: Option<&str>,
    chat: Option<&str>,
    workspace: &str,
    message: &str,
    asked_by: &str,
) -> anyhow::Result<(Vec<cluaiz_agents::memory::notes::Note>, Vec<cluaiz_agents::memory::notes::Note>)> {
    let all = cluaiz_agents::memory::notes::NoteStore::shared().all()?;
    let note_items = note_items(&all);
    // A chat of an organisation gets none of the Personal notes that go to every chat
    let of_org = cluaiz_agents::workspace::homes::base_of(std::path::Path::new(workspace)).is_some();
    let live: Vec<_> = cluaiz_agents::memory::notes::open_to(all, asked_by).into_iter().filter(|n| n.is_live() && n.belongs_to(user) && n.applies_to(chat, Some(workspace)) && (!of_org || n.owner.is_some())).collect();
    let pinned: Vec<_> = live.iter().filter(|n| n.pinned).cloned().collect();
    let others: Vec<_> = live.into_iter().filter(|n| !n.pinned).collect();
    if others.is_empty() || message.trim().is_empty() {
        return Ok((pinned, Vec::new()));
    }
    let query: std::collections::HashSet<String> = cluaiz_context::analyze::terms(message).into_iter().collect();
    let words: Vec<usize> = others
        .iter()
        .map(|n| {
            let terms: std::collections::HashSet<String> = cluaiz_context::analyze::terms(&n.text).into_iter().collect();
            let shared = terms.iter().filter(|t| query.contains(*t)).count();
            // Two shared words, or a third of a short note's words
            if shared >= 2 || (shared >= 1 && shared * 3 >= terms.len()) { shared } else { 0 }
        })
        .collect();
    let refs: Vec<String> = others.iter().map(|n| n.id.clone()).collect();
    let meaning = super::semantic::similarities(state, note_items, message, &refs).await;
    let floor = policy.notes_recall_pct as f32 / 100.0;
    let mut relevant: Vec<(f32, usize, usize)> = (0..others.len())
        .map(|i| (meaning.as_ref().map_or(0.0, |m| m[i]), words[i], i))
        .filter(|(similarity, shared, _)| *shared > 0 || (meaning.is_some() && *similarity >= floor))
        .collect();
    relevant.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(b.1.cmp(&a.1)));
    let chosen: Vec<usize> = relevant.into_iter().take(policy.notes_max as usize).map(|(_, _, i)| i).collect();
    Ok((pinned, chosen.into_iter().map(|i| others[i].clone()).collect()))
}

/// Every live note as an item of the notes memory session
pub fn note_items(all: &[cluaiz_agents::memory::notes::Note]) -> super::semantic::Items {
    super::semantic::Items {
        session: cluaiz_agents::memory::embeddings::NOTES_SESSION.to_string(),
        source: cluaiz_agents::memory::embeddings::Source::Note,
        all: all.iter().filter(|n| n.is_live()).map(|n| (n.id.clone(), n.text.clone())).collect(),
        prefix: "",
    }
}

/// The notes part of the system prompt
pub fn notes_system(notes: &[cluaiz_agents::memory::notes::Note]) -> String {
    if notes.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = notes.iter().map(|n| format!("- [{} · {}] {}", n.id, note_date(n), n.text)).collect();
    format!("{}\n{}", cluaiz_core::prompts::text("chat.notes_pinned"), lines.join("\n"))
}

/// The day a note was last written (`YYYY-MM-DD`): the model takes the newer of two notes that disagree
fn note_date(note: &cluaiz_agents::memory::notes::Note) -> &str {
    note.updated_at.get(..10).unwrap_or(&note.updated_at)
}

/// Notes that travel with the current message
pub fn notes_block(notes: &[cluaiz_agents::memory::notes::Note]) -> String {
    let lines: Vec<String> = notes.iter().map(|n| format!("[{} · {} · {}] {}", n.id, n.scope, note_date(n), n.text)).collect();
    format!("<notes>\n{}\n{}\n</notes>", cluaiz_core::prompts::text("chat.notes_record"), lines.join("\n"))
}

/// Schema of `task_update` (offered while a task is open)
pub fn task_schema() -> Value {
    json!({"type": "function", "function": {
        "name": TASK_UPDATE_TOOL,
        "description": "Keep track of the task you are doing over several turns: its goal, stage and where it stands now.",
        "parameters": {"type": "object", "properties": {
            "goal": {"type": "string"},
            "stage": {"type": "string", "enum": ["open", "in_progress", "blocked", "done", "abandoned"]},
            "checkpoint": {"type": "string", "description": "What is done and what comes next, in one or two sentences"}
        }, "required": ["goal", "stage"]}
    }})
}

/// The chat's open task, if any
pub fn open_task(chat: &str) -> Option<Task> {
    let map = chat_map_hot(chat)?;
    active_task(&map.tasks).cloned()
}

/// The block that keeps an open task in front of the model
pub fn task_block(task: &Task) -> String {
    let heading = cluaiz_core::prompts::render("chat.task", &[("stage", task.stage.as_str()), ("title", task.title.as_str())]);
    let mut block = format!("<task>\n{heading}\n{}", task.checkpoint);
    if !task.files.is_empty() {
        block.push_str(&format!("\n{}", cluaiz_core::prompts::render("chat.task_files", &[("files", task.files.join(", ").as_str())])));
    }
    block.push_str("\n</task>");
    block
}

/// Schemas of the memory meta-tools (offered when the prompt does not show the whole chat). The
/// recall tool names today's date (it changes once a day), so the model can turn "yesterday" or
/// "Monday" in any language into dates.
pub fn memory_schemas() -> Vec<Value> {
    let today = chrono::Local::now().date_naive();
    let yesterday = today.pred_opt().unwrap_or(today);
    vec![
        json!({"type": "function", "function": {
            "name": RECALL_TOOL,
            "description": format!(
                "Search the earlier messages of this chat that are not shown, or (scope workspace or all) other chats, which may need the user's approval. Returns short records with refs and times. \
                 When the user names a time in any language (yesterday, a weekday, a date, this morning), also set from and to. Today is {} ({}); for yesterday send from \"{yesterday}\" and to \"{yesterday}\".",
                today.format("%Y-%m-%d"),
                today.format("%A")
            ),
            "parameters": {"type": "object", "properties": {
                "query": {"type": "string"},
                "scope": {"type": "string", "enum": ["chat", "workspace", "all"], "description": "Default chat"},
                "from": {"type": "string", "description": "Earliest time: YYYY-MM-DD (from the start of that day) or YYYY-MM-DDTHH:MM"},
                "to": {"type": "string", "description": "Latest time: YYYY-MM-DD (to the end of that day) or YYYY-MM-DDTHH:MM"},
                "within_hours": {"type": "integer", "minimum": 1, "description": "Only this many hours before `to`, or before now without `to`"}
            }, "required": ["query"]}
        }}),
        json!({"type": "function", "function": {
            "name": OPEN_MEMORY_TOOL,
            "description": "Open one earlier message in full by its ref (for example m:12).",
            "parameters": {"type": "object", "properties": {"ref": {"type": "string"}}, "required": ["ref"]}
        }}),
    ]
}

/// Answers `recall`, `open_memory`, `task_update`, `remember` and `forget` for the chat
pub async fn run_memory_tool(state: &crate::AppState, chat: &str, name: &str, args: &Value, policy: &cluaiz_context::Policy, user: Option<&str>, asked_by: Option<&str>) -> String {
    let Some(map) = chat_map_hot(chat) else {
        return "The chat's earlier messages could not be read.".to_string();
    };
    let arg = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
    if name == REMEMBER_TOOL || name == FORGET_TOOL {
        let pos = map.cards.iter().map(|c| c.pos).max().unwrap_or(0);
        return notes_tool(state, chat, name, args, policy, user, asked_by, pos).await;
    }
    if name == TASK_UPDATE_TOOL {
        let (goal, stage) = (arg("goal"), arg("stage"));
        if goal.is_empty() || !matches!(stage.as_str(), "open" | "in_progress" | "blocked" | "done" | "abandoned") {
            return "task_update needs a goal and a stage (open, in_progress, blocked, done, abandoned).".to_string();
        }
        let pos = map.cards.iter().map(|c| c.pos).max().unwrap_or(0);
        let checkpoint: String = arg("checkpoint").chars().take(600).collect();
        let event = cluaiz_agents::memory::NewEvent::new("task", json!({ "goal": goal, "stage": stage, "checkpoint": checkpoint, "pos": pos }));
        return match cluaiz_agents::memory::store_for(chat).append(chat, vec![event]) {
            Ok(_) => cluaiz_core::prompts::render("chat.task_saved", &[("goal", goal.as_str()), ("stage", stage.as_str())]),
            Err(e) => format!("The task could not be saved: {e}"),
        };
    }
    if name == OPEN_MEMORY_TOOL {
        let reference = arg("ref");
        let Some(pos) = reference.strip_prefix("m:").and_then(|p| p.parse::<u64>().ok()) else {
            return format!("'{reference}' is not a ref; refs look like m:12.");
        };
        return match map.cards.iter().position(|c| c.pos == pos) {
            Some(i) => {
                let text: String = map.texts[i].chars().take(MAX_OPEN_CHARS).collect();
                format!("[m:{} · {} · {}]\n{}", pos, map.cards[i].ts.get(..16).unwrap_or(&map.cards[i].ts).replace('T', " "), map.cards[i].role, text)
            }
            None => format!("No message {reference} in this chat."),
        };
    }
    let query = arg("query");
    let scope = arg("scope");
    let hours = args.get("within_hours").and_then(Value::as_u64).map(|h| h.min(u32::MAX as u64) as u32);
    let window = match cluaiz_context::memory::window(Some(&arg("from")), Some(&arg("to")), hours, chrono::Utc::now()) {
        Ok(window) => window,
        Err(e) => return format!("recall: {e}."),
    };
    if matches!(scope.as_str(), "workspace" | "all") {
        if cluaiz_core::Settings::current().context.cross_chat == "deny" {
            return cluaiz_core::prompts::text("chat.recall_cross_chat_off");
        }
        let workspace = (scope == "workspace").then(current_workspace);
        return search_other_chats(&query, chat, None, workspace.as_deref(), window, 5);
    }
    // The message being answered is the newest user message; finding it says nothing
    let asking = map.asking();
    let hits = cluaiz_context::memory::search(&map.cards, &map.index, &query, &asking, window, 5);
    let hits = expand(&hits, &map.cards, &asking, 7);
    if hits.is_empty() {
        let cross_chat = cluaiz_core::Settings::current().context.cross_chat;
        // A chat with nothing before this message can only mean another chat: with allow it runs
        // here, with ask the user approved it before this call (needs_cross_chat_approval)
        if map.only_this_message() && cross_chat != "deny" {
            return search_other_chats(&query, chat, None, None, window, 5);
        }
        let none = cluaiz_core::prompts::render("chat.recall_none", &[("query", query.as_str())]);
        if cross_chat == "deny" {
            return none;
        }
        return format!("{none} {}", cluaiz_core::prompts::text("chat.recall_try_other_chats"));
    }
    // A hit found by what a tool returned gets the run's results, not the answer
    let mut shown = HashSet::new();
    let lines: Vec<(u64, String)> = hits
        .iter()
        .map(|hit| {
            let card = &map.cards[hit.card];
            if let Some(line) = map.matched_tool_output(hit).then(|| map.tool_only_line(card, &mut shown)).flatten() {
                return (card.pos, line);
            }
            let text: String = map.texts[hit.card].split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
            (card.pos, record_line(card, &text))
        })
        .collect();
    records(lines)
}

/// One recalled message: `[m:<pos> · <time> · <role>] <text>`
fn record_line(card: &Card, text: &str) -> String {
    let mut done = String::new();
    if !card.tools.is_empty() {
        done = format!(" · ran {}", card.tools.join(", "));
        if !card.files.is_empty() {
            done.push_str(&format!(" on {}", card.files.join(", ")));
        }
    }
    let title = card.enrichment.as_ref().map(|e| format!(" · {}", e.title)).unwrap_or_default();
    format!("[m:{} · {} · {}{}{}] {}", card.pos, card.ts.get(..16).unwrap_or(&card.ts).replace('T', " "), card.role, done, title, text)
}

/// Recalled messages in chat order, so a later correction reads after what it corrects
fn records(mut lines: Vec<(u64, String)>) -> String {
    lines.sort_by_key(|(pos, _)| *pos);
    let lines: Vec<String> = lines.into_iter().map(|(_, line)| line).collect();
    format!("{}\n{}", cluaiz_core::prompts::text("chat.recall"), lines.join("\n"))
}

/// Most messages and characters per message an episode summary request carries
const EPISODE_EXCERPT_MESSAGES: usize = 30;
const EPISODE_EXCERPT_CHARS: usize = 200;

/// The request for an episode summary: the instruction and an excerpt of its messages
pub fn episode_request(map: &ChatMap, episode: &Episode) -> String {
    let lines: Vec<String> = map
        .cards
        .iter()
        .enumerate()
        .filter(|(_, c)| (episode.first_pos..=episode.last_pos).contains(&c.pos) && !c.trivial)
        .take(EPISODE_EXCERPT_MESSAGES)
        .map(|(i, c)| {
            let text: String = map.texts[i].split_whitespace().collect::<Vec<_>>().join(" ").chars().take(EPISODE_EXCERPT_CHARS).collect();
            format!("{}: {}", if c.role == "user" { "User" } else { "Assistant" }, text)
        })
        .collect();
    format!("{}\n\n{}", cluaiz_core::prompts::text("chat.episode_summary"), lines.join("\n"))
}

/// Most other chats a cross-chat search looks at (newest first, written to within 90 days)
const CROSS_CHAT_LIMIT: usize = 50;
const CROSS_CHAT_DAYS: u64 = 90;

/// Whether this meta-tool call searches other chats and the policy wants the user to approve it:
/// scope workspace or all, or any recall from a chat with nothing before its current message
/// (which [`run_memory_tool`] answers from the other chats)
pub fn needs_cross_chat_approval(name: &str, payload: &str, chat: Option<&str>) -> bool {
    if name != RECALL_TOOL || cluaiz_core::Settings::current().context.cross_chat != "ask" {
        return false;
    }
    let scope = serde_json::from_str::<Value>(payload).ok().and_then(|args| args.get("scope").and_then(Value::as_str).map(str::to_string));
    matches!(scope.as_deref(), Some("workspace" | "all")) || chat.and_then(chat_map_hot).is_some_and(|map| map.only_this_message())
}

/// The workspace a chat was used in (from its first client message), if it was recorded
fn chat_workspace(chat: &str) -> Option<String> {
    let log = cluaiz_agents::memory::store_for(chat).read(chat).ok()?;
    log.events.iter().find_map(|e| e.str("workspace").map(str::to_string))
}

/// The current workspace folder (the owner of workspace notes)
pub fn current_workspace() -> String {
    cluaiz_agents::ToolsEngine::workspace_dir().to_string_lossy().to_string()
}

/// Messages of other chats that fit `query` (the chat's own messages excluded), within `window`: of the chats that
/// `user` may open. None: that the owner of this chat may open
pub fn search_other_chats(query: &str, this_chat: &str, user: Option<&str>, workspace: Option<&str>, window: Option<Window>, limit: usize) -> String {
    let mut found: Vec<(f32, String)> = Vec::new();
    let mut searched = 0;
    // Another user's sessions never come back
    // A header that cannot be read opens nothing
    let header_of = |id: &str| Some(cluaiz_agents::memory::store_for(id).header(id).ok()?.unwrap_or_default());
    let Some(user) = user.map(str::to_string).or_else(|| Some(cluaiz_agents::memory::directory::owner_of(&header_of(this_chat)?).to_string())) else {
        return "This chat cannot be read, so no other chat was searched.".into();
    };
    // Of a chat with a lock nothing is copied to one without it, also while it is open
    let here = header_of(this_chat);
    let chats: Vec<String> = super::background::chats_within(CROSS_CHAT_DAYS)
        .into_iter()
        .filter(|c| c != this_chat && header_of(c).is_some_and(|header| {
            cluaiz_agents::memory::directory::may_open(&header, &user) && !cluaiz_agents::memory::lock::apart(&header, here.as_ref())
        }))
        .take(CROSS_CHAT_LIMIT)
        .collect();
    for (rank, chat) in chats.iter().enumerate() {
        // "pichli chat": newer chats count more
        let recency = 1.5 * (1.0 - rank as f32 / chats.len().max(1) as f32);
        if let Some(workspace) = workspace {
            if chat_workspace(chat).as_deref() != Some(workspace) {
                continue;
            }
        }
        let Some(map) = chat_map_uncached(chat) else { continue };
        searched += 1;
        for hit in cluaiz_context::memory::search(&map.cards, &map.index, query, &HashSet::new(), window, 3) {
            let card = &map.cards[hit.card];
            let text: String = map.texts[hit.card].split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
            found.push((hit.score + recency, format!("[chat {} · m:{} · {} · {}] {}", chat, card.pos, card.ts.get(..16).unwrap_or(&card.ts).replace('T', " "), card.role, text)));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    if found.is_empty() {
        return format!("Nothing in {searched} other chats matches \"{query}\".");
    }
    let lines: Vec<String> = found.into_iter().take(limit).map(|(_, line)| line).collect();
    format!("{}\n{}", cluaiz_core::prompts::text("chat.recall_other_chats"), lines.join("\n"))
}

/// What auto-recall adds to a request
pub struct Evidence {
    /// The block put in front of the current message
    pub block: String,
    /// For the context report
    pub report: Value,
}

/// Recalled messages for `message`, among the transcript positions in `hidden`, within
/// `max_tokens` (estimated). With `outline_topics` (history_mode none, where the prompt shows no
/// earlier turn at all) the newest earlier topics are outlined too.
pub fn auto_recall(chat: &str, message: &str, hidden: &[usize], max_tokens: usize, outline_topics: bool) -> Option<Evidence> {
    let map = chat_map_hot(chat)?;
    let hidden: HashSet<u64> = hidden.iter().map(|i| *i as u64).collect();
    let visible: HashSet<u64> = map.cards.iter().map(|c| c.pos).filter(|pos| !hidden.contains(pos)).collect();
    let hits = recall(&map.cards, &map.index, message, &visible, None, MAX_HITS);
    // Linked messages come along: a later message on the same thing, the same file or value
    let hits = expand(&hits, &map.cards, &visible, MAX_HITS + MAX_LINKED);
    let mut lines: Vec<(u64, String)> = Vec::new();
    let mut refs = Vec::new();
    let mut used = 0;
    // A hit found by what a tool returned gets the run's results, not the answer
    let mut shown = HashSet::new();
    for hit in hits {
        let card = &map.cards[hit.card];
        let tool_only = map.matched_tool_output(&hit).then(|| map.tool_only_line(card, &mut shown)).flatten();
        let level = if tool_only.is_some() { "tool_only" } else { "summary" };
        let line = tool_only.unwrap_or_else(|| {
            let mut text: String = map.texts[hit.card].split_whitespace().collect::<Vec<_>>().join(" ");
            if text.chars().count() > MAX_SNIPPET_CHARS {
                text = text.chars().take(MAX_SNIPPET_CHARS).collect::<String>() + "…";
            }
            record_line(card, &text)
        });
        let tokens = cluaiz_agents::tool_search::tokens(line.len());
        if used + tokens > max_tokens {
            break;
        }
        used += tokens;
        refs.push(json!({ "ref": format!("m:{}", card.pos), "event": card.id, "score": (hit.score * 100.0).round() / 100.0, "why": hit.why, "level": level }));
        lines.push((card.pos, line));
    }
    // An outline of the earlier topics the prompt does not show (newest last), when room is left
    let mut outline = Vec::new();
    let topics = if outline_topics { MAX_OUTLINE } else { 0 };
    for episode in map.episodes.iter().filter(|e| (e.first_pos..=e.last_pos).all(|p| hidden.contains(&p))).rev().take(topics) {
        let line = format!(
            "[{} · {} – {} · {} messages] {}{}",
            episode.id,
            episode.start.get(..16).unwrap_or(&episode.start).replace('T', " "),
            episode.end.get(11..16).unwrap_or(""),
            episode.messages,
            episode.summary.as_ref().map_or(episode.title.clone(), |s| format!("{}: {}", s.title, s.summary)),
            if episode.files.is_empty() { String::new() } else { format!(" · files: {}", episode.files.join(", ")) }
        );
        let tokens = cluaiz_agents::tool_search::tokens(line.len());
        if used + tokens > max_tokens {
            break;
        }
        used += tokens;
        outline.push(line);
    }
    outline.reverse();
    if lines.is_empty() {
        return None;
    }
    let mut block = format!("<recall>\n{}", records(lines));
    if !outline.is_empty() {
        block.push_str(&format!("\n{}\n{}", cluaiz_core::prompts::text("chat.recall_outline"), outline.join("\n")));
    }
    block.push_str("\n</recall>");
    Some(Evidence { block, report: json!({ "hidden_messages": hidden.len(), "recalled": refs, "episodes": outline.len(), "tokens": used }) })
}

/// `remember` and `forget`: nothing is replaced by guessing. A new note is saved at once (a note
/// the user asked for is never lost); when it may repeat notes that are there (or, in a project,
/// facts of its memory), the model is shown them and forgets the one it replaces. `replaces`
/// replaces a note the model already knows. Changes follow the request's `notes_change`; a
/// project fact always waits for the user. `user` is the app's end user, `asked_by` the caller.
#[allow(clippy::too_many_arguments)]
async fn notes_tool(state: &crate::AppState, chat: &str, name: &str, args: &Value, policy: &cluaiz_context::Policy, user: Option<&str>, asked_by: Option<&str>, pos: u64) -> String {
    use cluaiz_agents::memory::notes::{self, Extra, NoteStore, FACT_PREFIX, KINDS};
    use cluaiz_agents::workspace::memory as facts;
    let render = cluaiz_core::prompts::render;
    let arg = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let history = policy.notes_history_days;
    let sources = vec![format!("{chat}:m:{pos}")];
    let change_off = policy.notes_change == "off";
    let failed = |e: anyhow::Error| format!("The note could not be saved: {e}");
    let kind = Some(arg("kind").to_ascii_lowercase()).filter(|k| KINDS.contains(&k.as_str()));
    let extra = Extra { user: user.map(str::to_string), kind: kind.clone() };
    // A note of another user of the app, or of another person, is not there for this one
    let caller = asked_by.unwrap_or_default();
    let theirs = |id: &str| -> anyhow::Result<bool> {
        let Some(note) = NoteStore::shared().all()?.into_iter().find(|n| n.id == notes::normalize_id(id)) else { return Ok(false) };
        Ok(!note.belongs_to(user) || !note.may_change(caller)?)
    };
    let scope = match arg("scope").as_str() {
        "chat" => "chat",
        // In an organisation a note for every chat is one of the user's own there, not a Personal one
        "global" if cluaiz_agents::workspace::homes::base_of(std::path::Path::new(&current_workspace())).is_none() => "global",
        _ => "workspace",
    };
    let owner = match scope {
        "chat" => Some(chat.to_string()),
        "workspace" => Some(current_workspace()),
        _ => None,
    };
    // A project fact is written into the user's project: it waits for the user, also in auto mode
    let project = super::project::project_for(scope, owner.as_deref());
    // A chat the app keeps (storage external): the note is an event of the chat, which goes to the
    // app with the answer; the Engine keeps no note on disk
    let external = cluaiz_agents::memory::is_external(chat);

    if name == FORGET_TOOL {
        let target = arg("id");
        if change_off {
            return cluaiz_core::prompts::text("chat.notes_change_off");
        }
        if external {
            let status = if policy.notes_change == "auto" { "confirmed" } else { "proposed" };
            return app_note(chat, json!({ "forget": target, "status": status, "by": "model", "source": sources }), status);
        }
        if let Some(fact) = target.strip_prefix(FACT_PREFIX) {
            let Some(dir) = &project else { return render("chat.note_not_found", &[("id", target.as_str())]) };
            let workspace = super::project::scan(dir);
            let Some(item) = facts::live(&workspace, fact) else { return render("chat.note_not_found", &[("id", target.as_str())]) };
            let text = item.body().unwrap_or_default();
            return match NoteStore::shared().propose_for_fact(&text, scope, owner.as_deref(), &target, true, asked_by, sources, extra, history) {
                Ok(note) => render("chat.note_change_proposed", &[("id", note.id.as_str())]),
                Err(e) => failed(e),
            };
        }
        let status = if policy.notes_change == "auto" { "confirmed" } else { "proposed" };
        let id = notes::normalize_id(&target);
        if match theirs(&id) { Ok(theirs) => theirs, Err(error) => return failed(error) } {
            return render("chat.note_not_found", &[("id", id.as_str())]);
        }
        return match NoteStore::shared().forget(&id, status, ("model", asked_by), history) {
            Ok(Some(change)) if status == "proposed" => render("chat.note_change_proposed", &[("id", change.note.id.as_str())]),
            Ok(Some(_)) => render("chat.note_forgotten", &[("id", id.as_str())]),
            Ok(None) => render("chat.note_not_found", &[("id", id.as_str())]),
            Err(e) => failed(e),
        };
    }

    let text: String = arg("text").chars().take(500).collect();
    if text.is_empty() {
        return "remember needs the text to keep.".to_string();
    }
    let replaces = arg("replaces");
    let add_status = if policy.notes == "auto" && project.is_none() { "confirmed" } else { "proposed" };
    if external {
        let mut event = json!({ "text": text, "scope": scope, "status": add_status, "by": "model", "source": sources, "kind": kind });
        if !replaces.is_empty() && replaces != "none" {
            event["replaces"] = json!(replaces);
        }
        return app_note(chat, event, add_status);
    }
    if let Err(error) = asked_by.map(cluaiz_agents::memory::directory::ensure_user).transpose() {
        return failed(error);
    }
    let store = NoteStore::shared();
    if replaces.is_empty() || replaces.eq_ignore_ascii_case("none") {
        // Saved first, so a note the user asked for is never lost; what it may repeat (notes of
        // the same scope, and the project's facts) is shown after, for the model to forget one
        let note = match store.add_with(&text, scope, owner.as_deref(), add_status, false, ("model", asked_by), sources, extra, history) {
            Ok(note) => note,
            Err(e) => return failed(e),
        };
        let saved = if add_status == "proposed" {
            render("chat.noted_proposed", &[("id", note.id.as_str())])
        } else {
            render("chat.noted", &[("id", note.id.as_str())])
        };
        if !replaces.is_empty() {
            return saved;
        }
        let all: Vec<_> = match store.all() { Ok(all) => all, Err(error) => return failed(error) }.into_iter().filter(|n| n.id != note.id).collect();
        let mut lines: Vec<String> = similar_notes(state, policy, &all, &text, scope, owner.as_deref(), user, caller).await.iter().map(|n| format!("[{} · {}] {}", n.id, note_date(n), n.text)).collect();
        if let Some(dir) = &project {
            let workspace = super::project::scan(dir);
            lines.extend(similar_facts(state, policy, &workspace, &text).await);
        }
        if lines.is_empty() || change_off {
            return saved;
        }
        return format!("{saved}
{}", render("chat.noted_similar", &[("notes", lines.join("
").as_str())]));
    }
    if change_off {
        return cluaiz_core::prompts::text("chat.notes_change_off");
    }
    if let Some(fact) = replaces.strip_prefix(FACT_PREFIX) {
        let live = project.as_ref().is_some_and(|dir| facts::live(&super::project::scan(dir), fact).is_some());
        if !live {
            return render("chat.note_not_found", &[("id", replaces.as_str())]);
        }
        return match store.propose_for_fact(&text, scope, owner.as_deref(), &replaces, false, asked_by, sources, extra, history) {
            Ok(note) => render("chat.note_change_proposed", &[("id", note.id.as_str())]),
            Err(e) => failed(e),
        };
    }
    let status = if policy.notes_change == "auto" && project.is_none() { "confirmed" } else { "proposed" };
    let id = notes::normalize_id(&replaces);
    if match theirs(&id) { Ok(theirs) => theirs, Err(error) => return failed(error) } {
        return render("chat.note_not_found", &[("id", id.as_str())]);
    }
    match store.replace(&id, &text, status, ("model", asked_by), sources, history) {
        Ok(Some(change)) if status == "proposed" => render("chat.note_change_proposed", &[("id", change.note.id.as_str())]),
        Ok(Some(change)) => render("chat.note_replaced", &[("id", change.note.id.as_str()), ("old", id.as_str())]),
        Ok(None) => render("chat.note_not_found", &[("id", id.as_str())]),
        Err(e) => failed(e),
    }
}

/// The request's `user` as notes keep it: trimmed, at most 128 characters, None when empty
pub fn note_user(user: Option<&str>) -> Option<String> {
    user.map(str::trim).filter(|u| !u.is_empty()).map(|u| u.chars().take(128).collect())
}

/// The live notes that may be about the same thing as `text` (same scope and owner), most alike
/// first: by meaning with an embedding model (`notes_similar_pct`), else by words
#[allow(clippy::too_many_arguments)]
pub async fn similar_notes<'a>(
    state: &crate::AppState,
    policy: &cluaiz_context::Policy,
    all: &'a [cluaiz_agents::memory::notes::Note],
    text: &str,
    scope: &str,
    owner: Option<&str>,
    user: Option<&str>,
    asked_by: &str,
) -> Vec<&'a cluaiz_agents::memory::notes::Note> {
    let candidates: Vec<&cluaiz_agents::memory::notes::Note> = all
        .iter()
        .filter(|n| n.is_live() && n.scope == scope && n.owner.as_deref() == owner && n.belongs_to(user) && n.role(asked_by).is_ok_and(|role| role.is_some()))
        .collect();
    let refs: Vec<String> = candidates.iter().map(|n| n.id.clone()).collect();
    match super::semantic::similarities(state, note_items(all), text, &refs).await {
        Some(scores) => top(candidates, &scores, policy.notes_similar_pct),
        None => cluaiz_agents::memory::notes::similar(candidates, text, scope, owner, user, SIMILAR_SHOWN).into_iter().map(|(note, _)| note).collect(),
    }
}

/// The project's facts that may be about the same thing as `text`, as `[fact:<name>] text` lines
async fn similar_facts(state: &crate::AppState, policy: &cluaiz_context::Policy, workspace: &cluaiz_agents::workspace::Workspace, text: &str) -> Vec<String> {
    use cluaiz_agents::memory::notes::FACT_PREFIX;
    let host = state.host.clone();
    let chosen = super::semantic::similar_facts_with(policy, &cluaiz_core::Settings::current().embeddings, workspace, "", text, SIMILAR_SHOWN, |entry, texts| async move {
        crate::handlers::embeddings::embed_texts(&host, &entry, texts).await
    })
    .await;
    chosen.iter().map(|item| format!("[{FACT_PREFIX}{}] {}", item.name, item.body().unwrap_or_default().trim())).collect()
}

/// The items with a similarity from `floor_pct`, most alike first, at most [`SIMILAR_SHOWN`]
fn top<T>(items: Vec<T>, scores: &[f32], floor_pct: u8) -> Vec<T> {
    super::semantic::top(items, scores, floor_pct, SIMILAR_SHOWN)
}

/// A note change in a chat the app keeps: an event of the chat for the app
fn app_note(chat: &str, payload: Value, status: &str) -> String {
    let event = cluaiz_agents::memory::NewEvent::new("note", payload);
    match cluaiz_agents::memory::store_for(chat).append(chat, vec![event]) {
        Ok(_) => cluaiz_core::prompts::render("chat.noted_by_app", &[("status", status)]),
        Err(e) => format!("The note could not be saved: {e}"),
    }
}
