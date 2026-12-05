//! Embeddings kept in the session's own log. A vector is one event of kind `embedding`, appended after
//! the event it embeds, through the same `EventStore` as the chat (file, SQL, Mongo, objects, plugin):
//! no store has vector code of its own.
//!
//! An `embedding` event has `target` (the embedded event's id), `chunk` and `chunks` (a long text is
//! cut into parts), `source` ([`Source`]), `model` ([`model_key`]: id and file size), `dims`, `hash`
//! (of the embedded text), `enc` ([`Encoding`]) and `vec` (the vector, base64), written by the author
//! `{"agent": "embedder", "model": <key>}`.
//!
//! Notes and project facts are not chat messages: they live in memory sessions (header kind
//! `memory`), one for notes ([`NOTES_SESSION`]) and one per project root ([`project_session`]), as
//! events `note` / `fact` / `document` with `ref` (the item's own key) and `text`; a changed text is
//! a `.edited` event that supersedes the old one, a removed item a `.retracted` event
//! ([`sync_items`]).
//!
//! The live index of a session ([`Index::build`]) keeps, for one model key, the newest vector of every
//! chunk whose target is still live: an event named by a later `supersedes` (an edit) or `retracts`
//! (a retraction or deletion) leaves the index; the log keeps everything. Vectors of other model keys
//! are never compared.

use super::events::{Event, NewEvent};
use super::store::{EventStore, HeaderChange};
use base64::Engine as _;
use cluaiz_core::{EmbeddingSettings as Settings, EmbeddingSource};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// The event kind of a vector
pub const KIND: &str = "embedding";
/// The header kind of a memory session (notes, project facts, documents)
pub const MEMORY_KIND: &str = "memory";
/// The memory session of saved notes
pub const NOTES_SESSION: &str = "memory_notes";

/// The memory session of a project's facts: one per project root
pub fn project_session(root: &std::path::Path) -> String {
    format!("memory_project_{:016x}", text_hash(&root.to_string_lossy()))
}

/// What identifies an embedding model's vectors: its id and the size of its file (a new file of
/// the same id makes other vectors)
pub fn model_key(model_id: &str, file_bytes: u64) -> String {
    format!("{model_id}@{file_bytes}")
}

/// A stable hash of a text (FNV-1a over the trimmed text)
pub fn text_hash(text: &str) -> u64 {
    text.trim().bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Cosine similarity of two vectors (0 when either is empty, zero or of another size)
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

/// What an embedded text is
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A user or assistant message
    Chat,
    /// The summary a compaction wrote
    Summary,
    /// A tool's result
    Tool,
    /// A saved note
    Note,
    /// A project fact or a section of a rule or project file
    Fact,
    /// A message of an agent's sub-session
    Agent,
    /// An ingested document
    Document,
}

impl Source {
    pub const ALL: [Source; 7] = [Source::Chat, Source::Summary, Source::Tool, Source::Note, Source::Fact, Source::Agent, Source::Document];

    pub fn as_str(self) -> &'static str {
        match self {
            Source::Chat => "chat",
            Source::Summary => "summary",
            Source::Tool => "tool",
            Source::Note => "note",
            Source::Fact => "fact",
            Source::Agent => "agent",
            Source::Document => "document",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }

    /// This source's settings
    pub fn settings(self, settings: &Settings) -> &EmbeddingSource {
        let s = &settings.sources;
        match self {
            Source::Chat => &s.chat,
            Source::Summary => &s.summary,
            Source::Tool => &s.tool,
            Source::Note => &s.note,
            Source::Fact => &s.fact,
            Source::Agent => &s.agent,
            Source::Document => &s.document,
        }
    }

    /// The model choice of this source: its own, else the default ("auto" or an id)
    pub fn model(self, settings: &Settings) -> &str {
        let own = self.settings(settings).model.trim();
        if own.is_empty() { settings.model.trim() } else { own }
    }

    /// The event kind of an item of a memory session (notes, facts, documents)
    fn item_kind(self) -> Option<&'static str> {
        match self {
            Source::Note => Some("note"),
            Source::Fact => Some("fact"),
            Source::Document => Some("document"),
            _ => None,
        }
    }
}

/// How a vector is written as text: little-endian f16 (default) or f32, base64. f16 halves the size
/// (768 dims: 2,048 characters, against 4,096 for f32 and about 7,500 as a JSON number list); on
/// normalised vectors its cosine error stays under 0.002 (test below).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Encoding {
    #[default]
    F16,
    F32,
}

impl Encoding {
    pub fn as_str(self) -> &'static str {
        match self {
            Encoding::F16 => "f16b64",
            Encoding::F32 => "f32b64",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Encoding::F16, Encoding::F32].into_iter().find(|e| e.as_str() == text)
    }
}

/// `vector` scaled to length 1 (a zero vector stays as it is), so cosine is a dot product
pub fn normalise(vector: &[f32]) -> Vec<f32> {
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm == 0.0 {
        return vector.to_vec();
    }
    vector.iter().map(|x| x / norm).collect()
}

/// A vector as text in `encoding`
pub fn encode(vector: &[f32], encoding: Encoding) -> String {
    let bytes: Vec<u8> = match encoding {
        Encoding::F16 => vector.iter().flat_map(|x| half::f16::from_f32(*x).to_le_bytes()).collect(),
        Encoding::F32 => vector.iter().flat_map(|x| x.to_le_bytes()).collect(),
    };
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The vector of [`encode`]; None for text that is not one
pub fn decode(text: &str, encoding: Encoding) -> Option<Vec<f32>> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
    match encoding {
        Encoding::F16 => (bytes.len() % 2 == 0).then(|| bytes.chunks_exact(2).map(|b| half::f16::from_le_bytes([b[0], b[1]]).to_f32()).collect()),
        Encoding::F32 => (bytes.len() % 4 == 0).then(|| bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()),
    }
}

fn hash_hex(text: &str) -> String {
    format!("{:016x}", text_hash(text))
}

/// A text to embed
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub target: String,
    pub source: Source,
    pub chunk: usize,
    pub chunks: usize,
    pub text: String,
}

impl Job {
    /// The `embedding` event of this job's vector
    pub fn event(&self, model_key: &str, vector: &[f32], settings: &Settings) -> NewEvent {
        let vector = if settings.normalise { normalise(vector) } else { vector.to_vec() };
        let encoding = Encoding::parse(&settings.encoding).unwrap_or_default();
        NewEvent::new(
            KIND,
            json!({
                "target": self.target,
                "chunk": self.chunk,
                "chunks": self.chunks,
                "source": self.source.as_str(),
                "model": model_key,
                "dims": vector.len(),
                "hash": hash_hex(&self.text),
                "enc": encoding.as_str(),
                "vec": encode(&vector, encoding),
            }),
        )
        .by(super::events::agent_author("embedder", model_key))
    }
}

/// `text` cut into parts of at most `max` characters, at a paragraph, line or space when there is one,
/// each repeating `overlap` characters of the one before
pub fn chunks(text: &str, max: usize, overlap: usize) -> Vec<String> {
    let text = text.trim();
    let max = max.max(1);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return if text.is_empty() { Vec::new() } else { vec![text.to_string()] };
    }
    let overlap = overlap.min(max / 2);
    let mut parts = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + max).min(chars.len());
        if end < chars.len() {
            let window = &chars[start..end];
            let cut = [&['\n', '\n'][..], &['\n'][..], &[' '][..]]
                .iter()
                .find_map(|sep| (sep.len()..window.len()).rev().find(|&i| window[i - sep.len()..i] == **sep).filter(|&i| i > max / 2));
            if let Some(cut) = cut {
                end = start + cut;
            }
        }
        let part: String = chars[start..end].iter().collect::<String>().trim().to_string();
        if !part.is_empty() {
            parts.push(part);
        }
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(overlap).max(start + 1);
    }
    parts
}

/// A markdown text cut at its headings first, then each section by [`chunks`]
pub fn sections(text: &str, max: usize, overlap: usize) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        if line.starts_with('#') && !current.trim().is_empty() {
            parts.extend(chunks(&current, max, overlap));
            current.clear();
        }
        current.push_str(line);
        current.push('\n');
    }
    parts.extend(chunks(&current, max, overlap));
    parts
}

/// The text and source of an event that can be embedded, under `settings`; `agent` marks the
/// messages of an agent's sub-session
pub fn embeddable(event: &Event, settings: &Settings, agent: bool) -> Option<(Source, String)> {
    let (source, text) = match event.kind.as_str() {
        "message" | "message.edited" => {
            let role = event.str("role").unwrap_or_default();
            if !matches!(role, "user" | "assistant") {
                return None;
            }
            (if agent { Source::Agent } else { Source::Chat }, event.str("text")?.to_string())
        }
        super::app_messages::KIND => {
            let message = event.data.get("message")?;
            let role = message.get("sender").or_else(|| message.get("role")).and_then(Value::as_str).unwrap_or_default();
            if role.eq_ignore_ascii_case("system") || role.eq_ignore_ascii_case("tool") {
                return None;
            }
            let text = message.get("text").or_else(|| message.get("content")).and_then(Value::as_str)?;
            (if agent { Source::Agent } else { Source::Chat }, text.to_string())
        }
        "context_edit" if event.str("op") == Some("compaction") => {
            (Source::Summary, event.data.get("detail")?.get("summary")?.as_str()?.to_string())
        }
        "tool_result" => {
            let result = event.data.get("result")?;
            (Source::Tool, result.as_str().map(str::to_string).unwrap_or_else(|| result.to_string()))
        }
        "note" | "note.edited" => (Source::Note, event.str("text")?.to_string()),
        "fact" | "fact.edited" => (Source::Fact, event.str("text")?.to_string()),
        "document" | "document.edited" => (Source::Document, event.str("text")?.to_string()),
        _ => return None,
    };
    (settings.enabled && source.settings(settings).enabled && !text.trim().is_empty()).then_some((source, text))
}

/// Ids of the events no longer live: named by a later `supersedes` or `retracts`, and the App's
/// messages (`app.message`) replaced by a newer version of the same `msg_id` or deleted
/// (`app.message.deleted`)
pub fn dead_targets(events: &[Event]) -> HashSet<&str> {
    let mut dead: HashSet<&str> = events.iter().flat_map(|e| ["supersedes", "retracts"].into_iter().filter_map(move |k| e.str(k))).collect();
    let mut current: HashMap<&str, &str> = HashMap::new();
    for event in events {
        let Some(msg) = event.str("msg_id") else { continue };
        match event.kind.as_str() {
            super::app_messages::KIND => {
                if let Some(old) = current.insert(msg, event.id.as_str()) {
                    dead.insert(old);
                }
            }
            super::app_messages::DELETED => {
                if let Some(old) = current.remove(msg) {
                    dead.insert(old);
                }
            }
            _ => {}
        }
    }
    dead
}

/// The parts of an embeddable text: by headings for facts and documents, by size for the rest
fn parts_of(source: Source, text: &str, settings: &Settings) -> Vec<String> {
    match source {
        Source::Fact | Source::Document => sections(text, settings.chunk_chars, settings.overlap_chars),
        _ => chunks(text, settings.chunk_chars, settings.overlap_chars),
    }
}

/// The texts of `events` still without a vector of the model each source uses: `model_of(source)`
/// gives that model's key, None when the source has no usable model. A chunk whose text changed is
/// embedded again.
pub fn pending(events: &[Event], settings: &Settings, agent: bool, model_of: impl Fn(Source) -> Option<String>) -> Vec<Job> {
    let dead = dead_targets(events);
    let mut have: HashSet<(&str, usize, &str, &str)> = HashSet::new();
    for e in events.iter().filter(|e| e.kind == KIND) {
        if let (Some(t), Some(m), Some(h)) = (e.str("target"), e.str("model"), e.str("hash")) {
            have.insert((t, e.data.get("chunk").and_then(Value::as_u64).unwrap_or(0) as usize, m, h));
        }
    }
    let mut jobs = Vec::new();
    for event in events.iter().filter(|e| !dead.contains(e.id.as_str())) {
        let Some((source, text)) = embeddable(event, settings, agent) else { continue };
        let Some(model) = model_of(source) else { continue };
        let parts = parts_of(source, &text, settings);
        let total = parts.len();
        for (chunk, part) in parts.into_iter().enumerate() {
            if !have.contains(&(event.id.as_str(), chunk, model.as_str(), hash_hex(&part).as_str())) {
                jobs.push(Job { target: event.id.clone(), source, chunk, chunks: total, text: part });
            }
        }
    }
    jobs
}

/// `settings` with `source` switched on
fn enable(settings: &mut Settings, source: Source) {
    let s = &mut settings.sources;
    let slot = match source {
        Source::Chat => &mut s.chat,
        Source::Summary => &mut s.summary,
        Source::Tool => &mut s.tool,
        Source::Note => &mut s.note,
        Source::Fact => &mut s.fact,
        Source::Agent => &mut s.agent,
        Source::Document => &mut s.document,
    };
    slot.enabled = true;
}

/// How many embeddable chunks of `source` the log has, and how many of them have a vector of
/// `model_key` for their current text
pub fn coverage(events: &[Event], settings: &Settings, agent: bool, source: Source, model_key: &str) -> (usize, usize) {
    let mut all = settings.clone();
    all.enabled = true;
    enable(&mut all, source);
    let dead = dead_targets(events);
    let total: usize = events
        .iter()
        .filter(|e| !dead.contains(e.id.as_str()))
        .filter_map(|e| embeddable(e, &all, agent).filter(|(s, _)| *s == source).map(|(s, text)| parts_of(s, &text, settings).len()))
        .sum();
    let missing = pending(events, &all, agent, |s| (s == source).then(|| model_key.to_string())).len();
    (total, total.saturating_sub(missing))
}

/// The model key a search of `source` in this log uses: `wanted` (the current choice) once it covers
/// `switch_at_coverage` of the source's chunks, else the key with the most vectors of the source,
/// so search keeps answering while a new model reindexes
pub fn active_model(events: &[Event], settings: &Settings, agent: bool, source: Source, wanted: &str) -> String {
    let (total, covered) = coverage(events, settings, agent, source, wanted);
    if total == 0 || covered as f32 >= settings.switch_at_coverage * total as f32 {
        return wanted.to_string();
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for e in events.iter().filter(|e| e.kind == KIND && e.str("source") == Some(source.as_str())) {
        if let Some(model) = e.str("model") {
            *counts.entry(model).or_default() += 1;
        }
    }
    counts.into_iter().filter(|(m, _)| *m != wanted).max_by_key(|(m, n)| (*n, std::cmp::Reverse(*m))).map_or_else(|| wanted.to_string(), |(m, _)| m.to_string())
}

/// The text of one chunk of an embeddable event (what its vector was made from)
pub fn chunk_text(event: &Event, settings: &Settings, agent: bool, chunk: usize) -> Option<String> {
    let mut all = settings.clone();
    all.enabled = true;
    for source in Source::ALL {
        enable(&mut all, source);
    }
    let (source, text) = embeddable(event, &all, agent)?;
    parts_of(source, &text, settings).into_iter().nth(chunk)
}

/// A kept vector
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub target: String,
    pub chunk: usize,
    pub source: Source,
    pub hash: String,
    pub seq: u64,
    pub ts: String,
    pub vector: Vec<f32>,
}

/// The live vectors of one session for one model key
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub session: String,
    pub model: String,
    pub entries: Vec<Entry>,
}

impl Index {
    /// The newest vector of each live (target, chunk) of `model_key`; vectors are normalised here,
    /// so a search is a dot product
    pub fn build(session: &str, events: &[Event], model_key: &str) -> Self {
        let dead = dead_targets(events);
        let mut newest: HashMap<(&str, usize), Entry> = HashMap::new();
        for event in events.iter().filter(|e| e.kind == KIND && e.str("model") == Some(model_key)) {
            let encoding = event.str("enc").and_then(Encoding::parse);
            let (Some(target), Some(source), Some(vector)) =
                (event.str("target"), event.str("source").and_then(Source::parse), event.str("vec").zip(encoding).and_then(|(v, e)| decode(v, e)))
            else {
                continue;
            };
            if dead.contains(target) {
                continue;
            }
            let chunk = event.data.get("chunk").and_then(Value::as_u64).unwrap_or(0) as usize;
            newest.insert(
                (target, chunk),
                Entry {
                    target: target.to_string(),
                    chunk,
                    source,
                    hash: event.str("hash").unwrap_or_default().to_string(),
                    seq: event.seq,
                    ts: event.ts.clone(),
                    vector: normalise(&vector),
                },
            );
        }
        let mut entries: Vec<Entry> = newest.into_values().collect();
        entries.sort_by_key(|e| (e.seq, e.chunk));
        Self { session: session.to_string(), model: model_key.to_string(), entries }
    }

    /// Bytes the index takes in RAM
    pub fn ram_bytes(&self) -> usize {
        self.entries.iter().map(|e| e.vector.len() * 4 + e.target.len() + e.hash.len() + e.ts.len() + 96).sum()
    }
}

/// Which vectors a search looks at
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Filter {
    /// Only these sources; empty: all
    #[serde(default)]
    pub sources: Vec<Source>,
    /// Only vectors written at or after this time (RFC 3339)
    #[serde(default)]
    pub since: Option<String>,
}

impl Filter {
    fn keeps(&self, entry: &Entry) -> bool {
        (self.sources.is_empty() || self.sources.contains(&entry.source)) && self.since.as_deref().is_none_or(|since| entry.ts.as_str() >= since)
    }
}

/// A search result
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub session: String,
    pub target: String,
    pub chunk: usize,
    pub source: Source,
    pub score: f32,
}

/// A search a store may answer itself (`EventStore::vector_search`)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorQuery {
    pub sessions: Vec<String>,
    pub model: String,
    pub vector: Vec<f32>,
    pub filter: Filter,
    pub min_score: f32,
    pub k: usize,
}

/// The `k` vectors of `indexes` most alike `query` (cosine), from `min_score` on, best first. Only
/// indexes of `model_key` are read.
pub fn search(indexes: &[Index], model_key: &str, query: &[f32], filter: &Filter, min_score: f32, k: usize) -> Vec<Hit> {
    let query = normalise(query);
    let mut hits: Vec<Hit> = indexes
        .iter()
        .filter(|index| index.model == model_key)
        .flat_map(|index| {
            let query = &query;
            index.entries.iter().filter(|e| filter.keeps(e)).map(move |e| Hit {
                session: index.session.clone(),
                target: e.target.clone(),
                chunk: e.chunk,
                source: e.source,
                score: dot(query, &e.vector),
            })
        })
        .filter(|hit| hit.score >= min_score)
        .collect();
    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(k);
    hits
}

/// Dot product of two vectors of the same size (0 otherwise)
fn dot(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The live items of a memory session: `ref` → (event id, text)
pub fn live_items(events: &[Event], source: Source) -> HashMap<String, (String, String)> {
    let Some(kind) = source.item_kind() else { return HashMap::new() };
    let mut items = HashMap::new();
    for event in events {
        let Some(key) = event.str("ref") else { continue };
        match event.kind.strip_prefix(kind) {
            Some("" | ".edited") => {
                items.insert(key.to_string(), (event.id.clone(), event.str("text").unwrap_or_default().to_string()));
            }
            Some(".retracted") => {
                items.remove(key);
            }
            _ => {}
        }
    }
    items
}

/// Adds, replaces (`text` given) or retracts (`text` None) one document of a session; returns the
/// session's events after the change
pub fn sync_document(store: &dyn EventStore, session: &str, reference: &str, text: Option<&str>) -> anyhow::Result<Vec<Event>> {
    let mut events = store.read(session)?.events;
    resolve_texts(store, session, &mut events);
    let live = live_items(&events, Source::Document);
    let change = match (live.get(reference), text) {
        (None, Some(text)) => Some(NewEvent::new("document", json!({ "ref": reference, "text": text }))),
        (Some((id, old)), Some(text)) if old.trim() != text.trim() => {
            Some(NewEvent::new("document.edited", json!({ "ref": reference, "text": text, "supersedes": id })))
        }
        (Some((id, _)), None) => Some(NewEvent::new("document.retracted", json!({ "ref": reference, "retracts": id }))),
        _ => None,
    };
    if let Some(change) = change {
        let mut written = store.append(session, vec![change])?;
        resolve_texts(store, session, &mut written);
        events.extend(written);
        store.sync(session)?;
    }
    Ok(events)
}

/// Long texts are kept as blobs (`{"blob": …}`, see `backends::move_large_fields`): the `text`,
/// `result` and compaction `detail` fields of embeddable events are read back from the session's
/// blobs here, so a long message or document is embedded like a short one
pub fn resolve_texts(store: &dyn EventStore, session: &str, events: &mut [Event]) {
    let read = |value: &mut Value| {
        if let Some(reference) = value.get("blob").and_then(Value::as_str) {
            match store.get_blob(session, reference).map(String::from_utf8) {
                Ok(Ok(text)) => *value = Value::String(text),
                _ => tracing::warn!("⚠️ [Embeddings] Blob {} of session {} not read", reference, session),
            }
        }
    };
    for event in events.iter_mut() {
        let field = match event.kind.as_str() {
            "message" | "message.edited" | "note" | "note.edited" | "fact" | "fact.edited" | "document" | "document.edited" => "text",
            "tool_result" => "result",
            "context_edit" => "detail",
            _ => continue,
        };
        if let Some(value) = event.data.get_mut(field) {
            read(value);
            if field == "detail" {
                if let Some(summary) = value.get_mut("summary") {
                    read(summary);
                }
            }
        }
    }
}

/// The project files of `include` (globs from `root`) up to `max_file_kb`, as `(file:<path from the
/// root>, text)`, sorted; files that are not UTF-8 text are skipped
pub fn project_files(root: &std::path::Path, include: &[String], max_file_kb: u64) -> Vec<(String, String)> {
    let mut found = std::collections::BTreeMap::new();
    for pattern in include {
        let full = root.join(pattern);
        let Ok(paths) = glob::glob(&full.to_string_lossy()) else { continue };
        for path in paths.flatten() {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_file() || meta.len() > max_file_kb * 1024 {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if !text.trim().is_empty() {
                found.insert(format!("file:{rel}"), text);
            }
        }
    }
    found.into_iter().collect()
}

/// Brings a memory session's items in line with `items` (`(ref, text)`): a new ref is a `<kind>`
/// event, a changed text a `<kind>.edited` event that supersedes the old one, and when `complete`
/// names a ref prefix (the caller gave every item of refs with that prefix; "" for all) a ref of
/// that prefix no longer given is a `<kind>.retracted` event. The
/// session is marked `memory` on its first write. Returns the session's events after the change.
pub fn sync_items(store: &dyn EventStore, session: &str, source: Source, items: &[(String, String)], complete: Option<&str>) -> anyhow::Result<Vec<Event>> {
    let kind = source.item_kind().ok_or_else(|| anyhow::anyhow!("{} has no memory items", source.as_str()))?;
    let mut events = store.read(session)?.events;
    resolve_texts(store, session, &mut events);
    let live = live_items(&events, source);
    let mut changes = Vec::new();
    for (key, text) in items {
        match live.get(key) {
            None => changes.push(NewEvent::new(kind, json!({ "ref": key, "text": text }))),
            Some((id, old)) if old.trim() != text.trim() => {
                changes.push(NewEvent::new(&format!("{kind}.edited"), json!({ "ref": key, "text": text, "supersedes": id })))
            }
            Some(_) => {}
        }
    }
    if let Some(prefix) = complete {
        let given: HashSet<&str> = items.iter().map(|(k, _)| k.as_str()).collect();
        let mut gone: Vec<(&String, &(String, String))> = live.iter().filter(|(k, _)| k.starts_with(prefix) && !given.contains(k.as_str())).collect();
        gone.sort();
        changes.extend(gone.into_iter().map(|(key, (id, _))| NewEvent::new(&format!("{kind}.retracted"), json!({ "ref": key, "retracts": id }))));
    }
    if changes.is_empty() {
        return Ok(events);
    }
    let first = store.header(session)?.is_none();
    let mut written = store.append(session, changes)?;
    resolve_texts(store, session, &mut written);
    events.extend(written);
    if first {
        store.set_header(session, HeaderChange { kind: Some(Some(MEMORY_KIND.to_string())), title: Some(Some(format!("{} memory", source.as_str()))), ..Default::default() })?;
    }
    store.sync(session)?;
    Ok(events)
}

/// The best score of each item ref of a memory session against `query` (0 for an item without a
/// vector of the index's model)
pub fn item_scores(index: &Index, events: &[Event], source: Source, query: &[f32], refs: &[String]) -> Vec<f32> {
    let live = live_items(events, source);
    let query = normalise(query);
    let mut best: HashMap<&str, f32> = HashMap::new();
    for entry in &index.entries {
        let score = dot(&query, &entry.vector);
        let slot = best.entry(entry.target.as_str()).or_insert(f32::MIN);
        *slot = slot.max(score);
    }
    refs.iter().map(|r| live.get(r).and_then(|(id, _)| best.get(id.as_str()).copied()).unwrap_or(0.0)).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::memory::backends::{tests::RamBackend, Generic};
    use crate::memory::store::JsonlStore;

    /// A fake model: one dimension per letter a..z, counted
    fn embed(text: &str) -> Vec<f32> {
        let mut v = vec![0.0f32; 26];
        for c in text.to_lowercase().bytes().filter(u8::is_ascii_lowercase) {
            v[(c - b'a') as usize] += 1.0;
        }
        v
    }

    /// Embeds every pending job and appends its vector, as the background queue does
    fn index_pending(store: &dyn EventStore, session: &str, settings: &Settings, model: &str) -> usize {
        let events = store.read(session).unwrap().events;
        let jobs = pending(&events, settings, false, |_| Some(model.to_string()));
        let made: Vec<NewEvent> = jobs.iter().map(|j| j.event(model, &embed(&j.text), settings)).collect();
        store.append(session, made).unwrap().len()
    }

    fn message(role: &str, text: &str, pos: usize) -> NewEvent {
        NewEvent::new("message", json!({ "role": role, "text": text, "pos": pos }))
    }

    pub(crate) fn lifecycle(store: &dyn EventStore) {
        let settings = Settings::default();
        let s = format!("s_embed_{}", uuid::Uuid::new_v4().simple());
        let s = s.as_str();
        let written = store.append(s, vec![message("user", "zebra zoo zigzag", 0), message("assistant", "apple banana", 1)]).unwrap();
        store.append(s, vec![NewEvent::new("tool_result", json!({ "result": "quartz" }))]).unwrap();
        assert_eq!(index_pending(store, s, &settings, "m@1"), 2, "tool results are off by default");
        assert_eq!(index_pending(store, s, &settings, "m@1"), 0, "nothing twice");
        let index = Index::build(s, &store.read(s).unwrap().events, "m@1");
        let hits = search(&[index], "m@1", &embed("zoo zebra"), &Filter::default(), 0.0, 1);
        assert_eq!(hits[0].target, written[0].id);

        // An edit supersedes: the old vector leaves search, the new text gets its own line
        let edit = NewEvent::new("message.edited", json!({ "role": "user", "text": "kiwi", "pos": 0, "supersedes": written[0].id }));
        let edited = store.append(s, vec![edit]).unwrap();
        assert_eq!(index_pending(store, s, &settings, "m@1"), 1);
        let index = Index::build(s, &store.read(s).unwrap().events, "m@1");
        assert!(index.entries.iter().all(|e| e.target != written[0].id));
        assert_eq!(search(&[index], "m@1", &embed("kiwi"), &Filter::default(), 0.9, 5)[0].target, edited[0].id);

        // A retraction removes from search; the log keeps every line
        store.append(s, vec![NewEvent::new("message.retracted", json!({ "pos": 1, "retracts": written[1].id }))]).unwrap();
        let events = store.read(s).unwrap().events;
        let index = Index::build(s, &events, "m@1");
        assert_eq!(index.entries.len(), 1);
        assert_eq!(events.iter().filter(|e| e.kind == KIND).count(), 3);

        // A compaction summary gets its own vector; another model key is a separate index
        store.append(s, vec![NewEvent::new("context_edit", json!({ "op": "compaction", "detail": { "summary": "melon talk" } }))]).unwrap();
        assert_eq!(index_pending(store, s, &settings, "m@1"), 1);
        let events = store.read(s).unwrap().events;
        assert_eq!(coverage(&events, &settings, false, Source::Chat, "m@2"), (1, 0));
        assert_eq!(active_model(&events, &settings, false, Source::Chat, "m@2"), "m@1", "the old model serves until the new one covers");
        assert_eq!(index_pending(store, s, &settings, "m@2"), 2, "a new model reindexes the live texts");
        let events = store.read(s).unwrap().events;
        assert_eq!(coverage(&events, &settings, false, Source::Chat, "m@2"), (1, 1));
        assert_eq!(active_model(&events, &settings, false, Source::Chat, "m@2"), "m@2");
        let kiwi = events.iter().find(|e| e.id == edited[0].id).unwrap();
        assert_eq!(chunk_text(kiwi, &settings, false, 0).as_deref(), Some("kiwi"));
        let old = Index::build(s, &events, "m@1");
        let new = Index::build(s, &events, "m@2");
        assert_eq!((old.entries.len(), new.entries.len()), (2, 2));
        assert!(search(&[old.clone()], "m@2", &embed("melon"), &Filter::default(), 0.0, 5).is_empty(), "never across model keys");
        let only = Filter { sources: vec![Source::Summary], since: None };
        assert_eq!(search(&[old.clone()], "m@1", &embed("melon"), &only, 0.0, 5).len(), 1);
        let later = Filter { sources: vec![], since: Some("2999-01-01T00:00:00Z".into()) };
        assert!(search(&[old], "m@1", &embed("melon"), &later, 0.0, 5).is_empty());

        // Memory items: new, changed and removed notes
        let n = format!("memory_test_{}", uuid::Uuid::new_v4().simple());
        let items = vec![("n1".to_string(), "port 9090".to_string()), ("n2".to_string(), "tea at four".to_string())];
        sync_items(store, &n, Source::Note, &items, Some("")).unwrap();
        assert_eq!(store.header(&n).unwrap().unwrap().kind.as_deref(), Some(MEMORY_KIND));
        assert_eq!(index_pending(store, &n, &settings, "m@1"), 2);
        let events = sync_items(store, &n, Source::Note, &[("n1".into(), "port 8080".into())], Some("")).unwrap();
        assert_eq!(live_items(&events, Source::Note).len(), 1);
        assert_eq!(index_pending(store, &n, &settings, "m@1"), 1, "only the changed note is embedded again");
        let events = store.read(&n).unwrap().events;
        let index = Index::build(&n, &events, "m@1");
        assert_eq!(index.entries.len(), 1);
        let scores = item_scores(&index, &events, Source::Note, &embed("port 8080"), &["n1".into(), "n2".into()]);
        assert!(scores[0] > 0.99 && scores[1] == 0.0, "{scores:?}");
        let again = sync_items(store, &n, Source::Note, &[("n1".into(), "port 8080".into())], Some("")).unwrap();
        assert_eq!(again.len(), events.len(), "no change, no write");
        // A prefix limits what a complete list retracts
        let events = sync_items(store, &n, Source::Note, &[("file:a".into(), "alpha".into())], None).unwrap();
        assert_eq!(live_items(&events, Source::Note).len(), 2);
        let events = sync_items(store, &n, Source::Note, &[], Some("n")).unwrap();
        assert_eq!(live_items(&events, Source::Note).keys().collect::<Vec<_>>(), ["file:a"]);
    }

    #[test]
    fn test_embeddings_follow_edits_retractions_compaction_and_models_on_jsonl() {
        let dir = std::env::temp_dir().join(format!("cluaiz-embed-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(dir.clone());
        lifecycle(&store);
        // After a restart (a new store on the same folder) the indexes are the same
        let reopened = JsonlStore::new(dir.clone());
        let ids: Vec<String> = std::fs::read_dir(dir.join("sessions")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        for id in ids {
            let a = Index::build(&id, &store.read(&id).unwrap().events, "m@1");
            let b = Index::build(&id, &reopened.read(&id).unwrap().events, "m@1");
            assert_eq!(a.entries, b.entries);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_embeddings_follow_edits_retractions_compaction_and_models_on_a_backend() {
        lifecycle(&Generic::new(RamBackend::default()));
    }

    /// The lifecycle on real databases when their URLs are set: CLUAIZ_TEST_EMBED_POSTGRES_URL,
    /// CLUAIZ_TEST_EMBED_MYSQL_URL (databases of their own: the stores' conformance tests need empty
    /// ones), CLUAIZ_TEST_MONGODB_URL (database `cluaiz_embed_test`)
    #[test]
    fn test_embeddings_on_live_databases() {
        use crate::memory::backends::{document::DocumentBackend, sql::SqlBackend};
        let timeout = std::time::Duration::from_secs(30);
        for var in ["CLUAIZ_TEST_EMBED_POSTGRES_URL", "CLUAIZ_TEST_EMBED_MYSQL_URL"] {
            if let Ok(url) = std::env::var(var) {
                lifecycle(&Generic::new(SqlBackend::connect(&url, timeout).unwrap()));
                eprintln!("{var}: embeddings passed");
            }
        }
        if let Ok(url) = std::env::var("CLUAIZ_TEST_MONGODB_URL") {
            lifecycle(&Generic::new(DocumentBackend::connect(&url, Some("cluaiz_embed_test"), timeout).unwrap()));
            eprintln!("mongodb: embeddings passed");
        }
    }

    #[test]
    fn test_vectors_round_trip_and_long_texts_are_chunked() {
        let v = vec![0.25f32, -1.5, 3.0e-7, f32::MAX];
        assert_eq!(decode(&encode(&v, Encoding::F32), Encoding::F32).unwrap(), v);
        assert_eq!(encode(&vec![0.0; 768], Encoding::F32).len(), 4_096);
        assert_eq!(encode(&vec![0.0; 768], Encoding::F16).len(), 2_048);
        assert!(decode("not base64!", Encoding::F16).is_none());
        // f16 against f32 cosine on 1,000 pseudo-random normalised pairs of 768 dims
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        };
        let mut worst = 0.0f32;
        for _ in 0..1_000 {
            let a = normalise(&(0..768).map(|_| next()).collect::<Vec<_>>());
            let b = normalise(&(0..768).map(|_| next()).collect::<Vec<_>>());
            let half = |v: &[f32]| decode(&encode(v, Encoding::F16), Encoding::F16).unwrap();
            worst = worst.max((cosine(&a, &b) - cosine(&half(&a), &half(&b))).abs());
        }
        eprintln!("f16 cosine error, worst of 1,000 pairs: {worst}");
        assert!(worst < 0.002, "{worst}");
        let text = (0..300).map(|i| format!("word{i}")).collect::<Vec<_>>().join(" ");
        let parts = chunks(&text, 200, 20);
        assert!(parts.len() > 5 && parts.iter().all(|p| p.chars().count() <= 200));
        assert!(parts[0].ends_with(char::is_numeric), "cut at a space: {}", parts[0]);
        assert_eq!(chunks("short", 200, 20), vec!["short"]);
        assert!(chunks("  ", 200, 20).is_empty());
        assert_eq!(sections("# A\none\n## B\ntwo\n", 200, 20), vec!["# A\none", "## B\ntwo"]);
        // A long message makes one job per chunk
        let event = Event { v: 1, id: "e1".into(), session: "s".into(), seq: 1, ts: String::new(), kind: "message".into(), data: json!({ "role": "user", "text": text }).as_object().unwrap().clone() };
        let jobs = pending(&[event], &Settings::default(), false, |_| Some("m@1".into()));
        assert!(jobs.len() > 1 && jobs.iter().all(|j| j.chunks == jobs.len()));
        assert_eq!(text_hash("a b"), text_hash(" a b "));
    }

    #[test]
    fn test_sources_follow_their_settings_and_models() {
        let mut settings = Settings::default();
        settings.sources.fact.model = "big-embed".into();
        assert_eq!((Source::Fact.model(&settings), Source::Chat.model(&settings)), ("big-embed", "auto"));
        let tool = Event { v: 1, id: "t".into(), session: "s".into(), seq: 1, ts: String::new(), kind: "tool_result".into(), data: json!({ "result": "x" }).as_object().unwrap().clone() };
        assert!(embeddable(&tool, &settings, false).is_none());
        settings.sources.tool.enabled = true;
        assert_eq!(embeddable(&tool, &settings, false).map(|(s, _)| s), Some(Source::Tool));
        settings.enabled = false;
        assert!(embeddable(&tool, &settings, false).is_none());
    }

    /// The App's messages: a newer version of a msg_id replaces the old vector, a deletion removes it
    #[test]
    fn test_app_messages_are_embedded_and_follow_their_versions() {
        let store = Generic::new(RamBackend::default());
        let settings = Settings::default();
        let app = |id: &str, sender: &str, text: &str| NewEvent::new("app.message", json!({ "msg_id": id, "message": { "id": id, "sender": sender, "text": text } }));
        store.append("app", vec![app("m1", "user", "zebra"), app("m2", "ai", "apple"), app("m0", "system", "rules")]).unwrap();
        assert_eq!(index_pending(&store, "app", &settings, "m@1"), 2, "system messages are not embedded");
        store.append("app", vec![app("m1", "user", "kiwi")]).unwrap();
        assert_eq!(index_pending(&store, "app", &settings, "m@1"), 1);
        store.append("app", vec![NewEvent::new("app.message.deleted", json!({ "msg_id": "m2" }))]).unwrap();
        let events = store.read("app").unwrap().events;
        let index = Index::build("app", &events, "m@1");
        assert_eq!(index.entries.len(), 1);
        let hit = &search(&[index], "m@1", &embed("kiwi"), &Filter::default(), 0.0, 3)[0];
        assert_eq!(chunk_text(events.iter().find(|e| e.id == hit.target).unwrap(), &settings, false, 0).as_deref(), Some("kiwi"));
    }

    /// A message over the blob size (8 KiB) is read back from its blob and embedded in chunks
    #[test]
    fn test_long_messages_kept_as_blobs_are_embedded() {
        let store = Generic::new(RamBackend::default());
        let long = "kiwi melon ".repeat(2_000);
        store.append("long", vec![message("user", &long, 0)]).unwrap();
        let mut events = store.read("long").unwrap().events;
        assert!(events[0].str("text").is_none(), "stored as a blob");
        resolve_texts(&store, "long", &mut events);
        let jobs = pending(&events, &Settings::default(), false, |_| Some("m@1".into()));
        assert!(jobs.len() >= 10, "{}", jobs.len());
        // The document of a chat session: added, replaced, removed
        let first = sync_document(&store, "long", "a.md", Some("# A\none")).unwrap();
        assert_eq!(live_items(&first, Source::Document).len(), 1);
        assert_eq!(store.header("long").unwrap().and_then(|h| h.kind), None, "a chat session stays a chat");
        let replaced = sync_document(&store, "long", "a.md", Some("# A\ntwo")).unwrap();
        assert_eq!(live_items(&replaced, Source::Document)["a.md"].1, "# A\ntwo");
        let removed = sync_document(&store, "long", "a.md", None).unwrap();
        assert!(live_items(&removed, Source::Document).is_empty());
    }

    #[test]
    fn test_project_files_follow_the_include_globs_and_size_limit() {
        let root = std::env::temp_dir().join(format!("cluaiz-proj-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(root.join(".agents/rules")).unwrap();
        std::fs::write(root.join("AGENT.md"), "# Agent\nUse tabs.").unwrap();
        std::fs::write(root.join(".agents/rules/style.md"), "# Style\nShort lines.").unwrap();
        std::fs::write(root.join("big.md"), "x".repeat(3 * 1024)).unwrap();
        std::fs::write(root.join("notes.txt"), "not included").unwrap();
        let include: Vec<String> = ["AGENT.md", ".agents/**/*.md", "big.md"].map(String::from).to_vec();
        let files = project_files(&root, &include, 2);
        let keys: Vec<&str> = files.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["file:.agents/rules/style.md", "file:AGENT.md"]);
        let _ = std::fs::remove_dir_all(root);
    }

    /// 5,000 messages: pending, index and one search stay fast
    #[test]
    fn test_a_big_session_indexes_and_searches() {
        let store = Generic::new(RamBackend::default());
        let msgs: Vec<NewEvent> = (0..5_000).map(|i| message(if i % 2 == 0 { "user" } else { "assistant" }, &format!("message number {i} about topic {}", i % 37), i)).collect();
        store.append("big", msgs).unwrap();
        let settings = Settings::default();
        assert_eq!(index_pending(&store, "big", &settings, "m@1"), 5_000);
        let started = std::time::Instant::now();
        let events = store.read("big").unwrap().events;
        let index = Index::build("big", &events, "m@1");
        let hits = search(&[index.clone()], "m@1", &embed("topic"), &Filter::default(), 0.0, 10);
        eprintln!("5,000 messages: index + search in {} ms, {} KiB", started.elapsed().as_millis(), index.ram_bytes() / 1024);
        assert_eq!((index.entries.len(), hits.len()), (5_000, 10));
        assert!(pending(&events, &settings, false, |_| Some("m@1".into())).is_empty());
    }
}
