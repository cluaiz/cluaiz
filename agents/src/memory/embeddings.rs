//! Embeddings kept in the session's own log. A vector is one event of kind `embedding`, appended right
//! after the event it embeds, through the same `EventStore` as the chat (file, SQL, Mongo, objects,
//! plugin): no store has its own vector code.
//!
//! An `embedding` event has `target` (the embedded event's id), `chunk` and `chunks` (a long text is cut
//! into parts), `source` ([`Source`]), `model` ([`super::vectors::model_key`]: id and file size), `dims`,
//! `hash` (of the embedded text), `enc` ([`Encoding`]) and `vec` (the vector, base64), written by
//! the author `{"agent": "embedder", "model": <key>}`.
//!
//! The live index of a session ([`Index::build`]) keeps, for one model key, the newest vector of every
//! chunk whose target is still live: an event named by a later `supersedes` (an edit) or `retracts`
//! (a retraction or deletion) leaves the index; the log keeps everything. Vectors of other model keys
//! are never compared.

use super::events::{Event, NewEvent};
use super::vectors::{cosine, text_hash};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The event kind of a vector
pub const KIND: &str = "embedding";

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
    /// A project fact or rule file section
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
}

/// One source's settings
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSettings {
    pub enabled: bool,
    /// Another embedding model for this source; empty: the default model
    pub model: String,
}

impl Default for SourceSettings {
    fn default() -> Self {
        Self { enabled: true, model: String::new() }
    }
}

/// Embedding settings; every limit is a setting with a default safe for a small machine
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    /// The default embedding model: "auto" (the installed embedding model, first by id) or an id
    pub model: String,
    pub sources: BTreeMap<Source, SourceSettings>,
    /// Longest chunk, in characters
    pub chunk_chars: usize,
    /// Characters a chunk repeats from the end of the one before
    pub overlap_chars: usize,
    /// Texts embedded in one call
    pub batch: usize,
    /// Texts embedded per minute at most (0: no limit)
    pub per_minute: u32,
    /// Seconds without a chat request before the background queue runs
    pub idle_seconds: u64,
    /// "cpu" or "gpu"
    pub device: String,
    /// RAM the loaded vectors of one search may take, in MiB
    pub max_ram_mb: u64,
    /// How vectors are written
    pub encoding: Encoding,
    /// Vectors are scaled to length 1 before they are written
    pub normalise: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let sources = Source::ALL
            .into_iter()
            .map(|s| (s, SourceSettings { enabled: s != Source::Tool, model: String::new() }))
            .collect();
        Self {
            enabled: true,
            model: "auto".into(),
            sources,
            chunk_chars: 2_000,
            overlap_chars: 200,
            batch: 16,
            per_minute: 600,
            idle_seconds: 5,
            device: "cpu".into(),
            max_ram_mb: 256,
            encoding: Encoding::F16,
            normalise: true,
        }
    }
}

impl Settings {
    pub fn source(&self, source: Source) -> SourceSettings {
        self.sources.get(&source).cloned().unwrap_or_else(|| Settings::default().sources[&source].clone())
    }

    /// The model choice of a source: its own, else the default
    pub fn model_for(&self, source: Source) -> &str {
        match self.sources.get(&source) {
            Some(s) if !s.model.trim().is_empty() => s.model.trim(),
            _ => self.model.trim(),
        }
    }
}

/// How a vector is written as text: little-endian f16 (default) or f32, base64. f16 halves the size
/// (768 dims: 2,048 characters, against 4,096 for f32 and about 7,500 as a JSON number list); on
/// normalised vectors its cosine error stays under 0.002 (test below).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Encoding {
    #[default]
    #[serde(rename = "f16b64")]
    F16,
    #[serde(rename = "f32b64")]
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
                "enc": settings.encoding.as_str(),
                "vec": encode(&vector, settings.encoding),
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
    (settings.enabled && settings.source(source).enabled && !text.trim().is_empty()).then_some((source, text))
}

/// Ids of the events a later event supersedes or retracts
fn dead_targets(events: &[Event]) -> HashSet<&str> {
    events
        .iter()
        .flat_map(|e| ["supersedes", "retracts"].into_iter().filter_map(move |k| e.str(k)))
        .collect()
}

/// A kept vector
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub target: String,
    pub chunk: usize,
    pub source: Source,
    pub hash: String,
    pub seq: u64,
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
    /// The newest vector of each live (target, chunk) of `model_key`
    pub fn build(session: &str, events: &[Event], model_key: &str) -> Self {
        let dead = dead_targets(events);
        let mut newest: HashMap<(&str, usize), Entry> = HashMap::new();
        for event in events.iter().filter(|e| e.kind == KIND && e.str("model") == Some(model_key)) {
            let (Some(target), Some(source), Some(vector)) =
                (event.str("target"), event.str("source").and_then(Source::parse), event.str("vec").and_then(|v| decode(v, event.str("enc").and_then(Encoding::parse)?)))
            else {
                continue;
            };
            if dead.contains(target) {
                continue;
            }
            let chunk = event.data.get("chunk").and_then(Value::as_u64).unwrap_or(0) as usize;
            newest.insert(
                (target, chunk),
                Entry { target: target.to_string(), chunk, source, hash: event.str("hash").unwrap_or_default().to_string(), seq: event.seq, vector },
            );
        }
        let mut entries: Vec<Entry> = newest.into_values().collect();
        entries.sort_by_key(|e| (e.seq, e.chunk));
        Self { session: session.to_string(), model: model_key.to_string(), entries }
    }

    /// Bytes the vectors take in RAM
    pub fn ram_bytes(&self) -> usize {
        self.entries.iter().map(|e| e.vector.len() * 4 + e.target.len() + e.hash.len() + 64).sum()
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
        let parts = chunks(&text, settings.chunk_chars, settings.overlap_chars);
        let total = parts.len();
        for (chunk, part) in parts.into_iter().enumerate() {
            if !have.contains(&(event.id.as_str(), chunk, model.as_str(), hash_hex(&part).as_str())) {
                jobs.push(Job { target: event.id.clone(), source, chunk, chunks: total, text: part });
            }
        }
    }
    jobs
}

/// Which vectors a search looks at
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Only these sources; empty: all
    pub sources: Vec<Source>,
}

/// A search result
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub session: String,
    pub target: String,
    pub chunk: usize,
    pub source: Source,
    pub score: f32,
}

/// The `limit` vectors of `indexes` most alike `query` (cosine), from `floor` on, best first. Only
/// indexes of `model_key` are read.
pub fn search(indexes: &[Index], model_key: &str, query: &[f32], filter: &Filter, floor: f32, limit: usize) -> Vec<Hit> {
    let mut hits: Vec<Hit> = indexes
        .iter()
        .filter(|index| index.model == model_key)
        .flat_map(|index| {
            index
                .entries
                .iter()
                .filter(|e| filter.sources.is_empty() || filter.sources.contains(&e.source))
                .map(move |e| Hit { session: index.session.clone(), target: e.target.clone(), chunk: e.chunk, source: e.source, score: cosine(query, &e.vector) })
        })
        .filter(|hit| hit.score >= floor)
        .collect();
    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::{tests::RamBackend, Generic};
    use crate::memory::store::{EventStore, JsonlStore};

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

    fn lifecycle(store: &dyn EventStore) {
        let settings = Settings::default();
        let s = "s_embed";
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
        assert_eq!(index_pending(store, s, &settings, "m@2"), 2, "a new model reindexes the live texts");
        let events = store.read(s).unwrap().events;
        let old = Index::build(s, &events, "m@1");
        let new = Index::build(s, &events, "m@2");
        assert_eq!((old.entries.len(), new.entries.len()), (2, 2));
        assert!(search(&[old.clone()], "m@2", &embed("melon"), &Filter::default(), 0.0, 5).is_empty(), "never across model keys");
        let only = Filter { sources: vec![Source::Summary] };
        assert_eq!(search(&[old], "m@1", &embed("melon"), &only, 0.0, 5).len(), 1);
    }

    #[test]
    fn test_embeddings_follow_edits_retractions_compaction_and_models_on_jsonl() {
        let dir = std::env::temp_dir().join(format!("cluaiz-embed-{}", uuid::Uuid::new_v4().simple()));
        lifecycle(&JsonlStore::new(dir.clone()));
        // After a restart (a new store on the same folder) the index is the same
        let store = JsonlStore::new(dir.clone());
        assert_eq!(Index::build("s_embed", &store.read("s_embed").unwrap().events, "m@1").entries.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_embeddings_follow_edits_retractions_compaction_and_models_on_a_backend() {
        lifecycle(&Generic::new(RamBackend::default()));
    }

    /// Runs the lifecycle on a real database when its URL is set (empty databases)
    #[test]
    fn test_embeddings_on_live_databases() {
        if let Ok(url) = std::env::var("CLUAIZ_TEST_MONGODB_URL") {
            let backend = crate::memory::backends::document::DocumentBackend::connect(&url, Some("cluaiz_embed_test"), std::time::Duration::from_secs(10)).unwrap();
            lifecycle(&Generic::new(backend));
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
        let mut next = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5 };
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
        // A long message makes one job per chunk
        let event = Event { v: 1, id: "e1".into(), session: "s".into(), seq: 1, ts: String::new(), kind: "message".into(), data: json!({ "role": "user", "text": text }).as_object().unwrap().clone() };
        let jobs = pending(&[event], &Settings::default(), false, |_| Some("m@1".into()));
        assert!(jobs.len() > 1 && jobs.iter().all(|j| j.chunks == jobs.len()));
    }

    #[test]
    fn test_settings_defaults_and_per_source_models() {
        let mut settings = Settings::default();
        assert!(!settings.source(Source::Tool).enabled && settings.source(Source::Chat).enabled);
        settings.sources.get_mut(&Source::Fact).unwrap().model = "big-embed".into();
        assert_eq!((settings.model_for(Source::Fact), settings.model_for(Source::Chat)), ("big-embed", "auto"));
        let parsed: Settings = serde_json::from_str(r#"{"sources":{"tool":{"enabled":true}}}"#).unwrap();
        assert!(parsed.source(Source::Tool).enabled && parsed.chunk_chars == 2_000);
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
