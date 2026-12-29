//! The Engine's embedding index over every session store: the background queue that embeds what the
//! logs hold (`run_queue`), and search (`search`). Vectors are `embedding` events in the session logs
//! (`cluaiz_agents::memory::embeddings`), so the work list is the logs themselves: a session whose
//! last seq moved is read again, the texts without a vector of their source's model are embedded in
//! batches, and nothing is lost when the Engine stops (the next start reads every session once).
//!
//! Limits are the `embeddings` settings: batch size, texts per minute, RAM per batch, idle-only mode
//! and CPU/GPU, with smaller values on a small machine (`EmbeddingSettings::pace`). In idle mode the
//! queue runs only when no chat request started for `idle_after_seconds`, so chat replies keep the
//! machine.

use crate::handlers::chat::semantic;
use cluaiz_agents::memory::embeddings::{self, Filter, Hit, Index, Source, VectorQuery};
use cluaiz_agents::memory::{store_for, SessionHeader};
use cluaiz_core::EmbeddingSettings;
use cluaiz_models::types::manifest::ModelRegistryEntry;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How often the queue looks for work when it has none
const TICK: Duration = Duration::from_secs(2);

/// Milliseconds since the Unix epoch of the last chat request
static LAST_CHAT_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Marks a chat request: the queue in idle mode waits `idle_after_seconds` from now
pub fn touch_chat() {
    LAST_CHAT_MS.store(now_ms(), Ordering::Relaxed);
}

/// What the queue has done since the Engine started
#[derive(Debug, Default, Clone, Serialize)]
pub struct QueueStatus {
    pub running: bool,
    /// "idle" (waiting for chat to be quiet), "working", "waiting" (rate limit), "failed" (resting
    /// after a failed batch), "off" or "no_model"
    pub state: String,
    pub texts_embedded: u64,
    pub batches: u64,
    pub errors: u64,
    pub last_error: Option<String>,
    /// Sessions read since start, and the ones still to check
    pub sessions_checked: u64,
    pub sessions_waiting: usize,
    pub last_batch_ms: u64,
}

struct Queue {
    status: QueueStatus,
    /// Session → (last seq, settings fingerprint) it was fully embedded at
    done: HashMap<String, (u64, u64)>,
    /// (session, model key, hash of the text) of the texts the model could not embed: not tried again
    /// until the text or the model changes, the session is reindexed or the Engine starts again
    refused: HashSet<(String, String, u64)>,
}

impl Queue {
    /// `jobs` without the texts their model refused
    fn open(&self, session: &str, jobs: Vec<embeddings::Job>, keys: &HashMap<Source, String>) -> Vec<embeddings::Job> {
        if self.refused.is_empty() {
            return jobs;
        }
        let refused = |j: &embeddings::Job| keys.get(&j.source).is_some_and(|k| self.refused.contains(&refusal(session, k, &j.text)));
        jobs.into_iter().filter(|j| !refused(j)).collect()
    }
}

fn refusal(session: &str, key: &str, text: &str) -> (String, String, u64) {
    (session.to_string(), key.to_string(), embeddings::text_hash(text))
}

/// The wait after `failures` failed batches in a row (a model that does not load, a store that cannot
/// be written): 10 s, doubled each time up to 43 minutes, so a lasting fault does not load the
/// model again and again
fn rest_after(failures: u32) -> Duration {
    TICK * 5 * 2u32.pow(failures.saturating_sub(1).min(8))
}

static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(|| Mutex::new(Queue { status: QueueStatus::default(), done: HashMap::new(), refused: HashSet::new() }));

fn queue() -> std::sync::MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The queue's counters
pub fn queue_status() -> QueueStatus {
    queue().status.clone()
}

/// Makes the queue read these sessions again (all when None); returns how many were marked
pub fn reindex(session: Option<&str>) -> usize {
    let mut q = queue();
    match session {
        Some(id) => {
            q.refused.retain(|(session, _, _)| session != id);
            q.done.remove(id).map_or(0, |_| 1)
        }
        None => {
            q.refused.clear();
            let n = q.done.len();
            q.done.clear();
            n
        }
    }
}

/// A fingerprint of what decides the pending work: sources, models, chunking
fn fingerprint(settings: &EmbeddingSettings, keys: &HashMap<Source, String>) -> u64 {
    let mut keys: Vec<_> = keys.iter().map(|(s, k)| format!("{}={k}", s.as_str())).collect();
    keys.sort();
    let text = format!("{}|{}|{}|{}|{}", serde_json::to_string(&settings.sources).unwrap_or_default(), keys.join(","), settings.chunk_chars, settings.overlap_chars, settings.enabled);
    embeddings::text_hash(&text)
}

/// The model of each source that is on and has an installed model
pub fn source_models(settings: &EmbeddingSettings) -> HashMap<Source, (ModelRegistryEntry, String)> {
    let mut found: HashMap<String, Option<(ModelRegistryEntry, String)>> = HashMap::new();
    Source::ALL
        .into_iter()
        .filter_map(|source| {
            if !(settings.enabled && source.settings(settings).enabled) {
                return None;
            }
            let choice = source.model(settings).to_string();
            let model = found.entry(choice.clone()).or_insert_with(|| semantic::embedding_model(&choice).map(|e| { let k = semantic::model_key(&e); (e, k) })).clone()?;
            Some((source, model))
        })
        .collect()
}

/// RAM of this machine in GiB (0 when unknown)
fn ram_gb() -> f64 {
    static RAM: LazyLock<f64> = LazyLock::new(|| cluaiz_runtime::gguf_hardware().memory.total_gb);
    *RAM
}

/// The work of one session: its jobs (all of one model, within `max_ram_mb`) and that model
struct Batch {
    session: String,
    model: ModelRegistryEntry,
    key: String,
    jobs: Vec<embeddings::Job>,
}

/// Finds the next batch, marking sessions with nothing to do as done. Blocking (reads stores).
fn next_batch(settings: &EmbeddingSettings, models: &HashMap<Source, (ModelRegistryEntry, String)>) -> Option<Batch> {
    let keys: HashMap<Source, String> = models.iter().map(|(s, (_, k))| (*s, k.clone())).collect();
    let print = fingerprint(settings, &keys);
    let headers = cluaiz_agents::memory::all_sessions(None);
    let waiting: Vec<&SessionHeader> = {
        let q = queue();
        headers.iter().filter(|h| q.done.get(&h.id) != Some(&(h.last_seq, print))).collect()
    };
    queue().status.sessions_waiting = waiting.len();
    let max_bytes = (settings.max_ram_mb as usize).max(1) * 1024 * 1024;
    for header in waiting {
        let store = store_for(&header.id);
        let mut events = match store.read(&header.id) {
            Ok(log) => log.events,
            Err(e) => {
                tracing::warn!("⚠️ [Embeddings] Session {} not read: {:#}", header.id, e);
                continue;
            }
        };
        embeddings::resolve_texts(&*store, &header.id, &mut events);
        let agent = header.kind.as_deref() == Some("agent");
        let jobs = embeddings::pending(&events, settings, agent, |s| keys.get(&s).cloned());
        let jobs = {
            let mut q = queue();
            q.status.sessions_checked += 1;
            let jobs = q.open(&header.id, jobs, &keys);
            if jobs.is_empty() {
                let last = events.last().map_or(header.last_seq, |e| e.seq.max(header.last_seq));
                q.done.insert(header.id.clone(), (last, print));
                continue;
            }
            jobs
        };
        // One model per backlog; texts up to the RAM limit. The queue embeds the backlog in batches
        // before it reads the session again, so a long session is read once, not once per batch
        let key = keys[&jobs[0].source].clone();
        let model = models[&jobs[0].source].0.clone();
        let mut bytes = 0;
        let jobs: Vec<embeddings::Job> = jobs
            .into_iter()
            .filter(|j| keys.get(&j.source) == Some(&key))
            .take_while(|j| {
                bytes += j.text.len();
                bytes <= max_bytes || bytes == j.text.len()
            })
            .collect();
        return Some(Batch { session: header.id.clone(), model, key, jobs });
    }
    None
}

/// Brings every project's memory session in line with its facts and the files of `project.include`.
/// Blocking (reads files and stores).
pub fn sync_projects(settings: &EmbeddingSettings) -> usize {
    if !(settings.enabled && settings.sources.fact.enabled) {
        return 0;
    }
    let mut synced = 0;
    let projects = match cluaiz_agents::workspace::projects::Projects::shared().list() {
        Ok(projects) => projects,
        Err(error) => { tracing::warn!("Project index store could not be read: {error:#}"); return 0; }
    };
    for project in projects {
        let workspace = cluaiz_agents::workspace::Workspace::for_folder(&project.work_dir, &[]);
        if let Some(error) = &workspace.memory_error { tracing::warn!("Project memory index could not be read: {error}"); continue; }
        let mut items = semantic::fact_items(&workspace);
        let facts: HashSet<String> = workspace.memory.iter().map(|i| i.path.to_string_lossy().replace('\\', "/")).collect();
        let root = workspace.root.to_string_lossy().replace('\\', "/");
        items.all.extend(
            embeddings::project_files(&workspace.root, &settings.project.include, settings.project.max_file_kb)
                .into_iter()
                .filter(|(key, _)| !facts.contains(&format!("{root}/{}", key.trim_start_matches("file:")))),
        );
        let store = store_for(&items.session);
        match embeddings::sync_items(&*store, &items.session, Source::Fact, &items.all, Some("")) {
            Ok(_) => synced += 1,
            Err(e) => tracing::warn!("⚠️ [Embeddings] Project {} not read: {:#}", project.project.id, e),
        }
    }
    synced
}

/// The background queue: runs for the life of the Engine
pub async fn run_queue(host: Arc<cluaiz_runtime::EngineHost>) {
    queue().status.running = true;
    let mut window: (Instant, u32) = (Instant::now(), 0);
    let mut projects_read: Option<Instant> = None;
    // The session being worked through, with the settings it was found under
    let mut backlog: Option<(Batch, EmbeddingSettings)> = None;
    // After a failed batch: the failures in a row, when to try again, and the model and settings
    let mut failed: Option<(u32, Instant, String, EmbeddingSettings)> = None;
    loop {
        let settings = cluaiz_core::Settings::current().embeddings;
        let (batch_size, per_minute, idle_only) = settings.pace(ram_gb());
        let set_state = |state: &str| queue().status.state = state.to_string();
        if !settings.enabled {
            set_state("off");
            tokio::time::sleep(TICK).await;
            continue;
        }
        if let Some((_, until, key, under)) = &failed {
            let (key, wanted) = (key.clone(), settings.clone());
            let same = *under == settings
                && tokio::task::spawn_blocking(move || source_models(&wanted).values().any(|(_, k)| *k == key)).await.unwrap_or(true);
            if !same {
                failed = None; // another model or other settings: tried at once
            } else if Instant::now() < *until {
                set_state("failed");
                tokio::time::sleep(TICK).await;
                continue;
            }
        }
        let quiet_ms = now_ms().saturating_sub(LAST_CHAT_MS.load(Ordering::Relaxed));
        if idle_only && quiet_ms < settings.idle_after_seconds * 1000 {
            set_state("idle");
            tokio::time::sleep(TICK).await;
            continue;
        }
        if window.0.elapsed() >= Duration::from_secs(60) {
            window = (Instant::now(), 0);
        }
        if per_minute > 0 && window.1 >= per_minute {
            set_state("waiting");
            tokio::time::sleep(Duration::from_secs(60).saturating_sub(window.0.elapsed()).max(Duration::from_millis(200))).await;
            continue;
        }
        if projects_read.is_none_or(|at| at.elapsed() >= Duration::from_secs(settings.project.scan_minutes.max(1) * 60)) {
            projects_read = Some(Instant::now());
            let settings = settings.clone();
            let _ = tokio::task::spawn_blocking(move || sync_projects(&settings)).await;
        }
        let room = if per_minute > 0 { (per_minute - window.1) as usize } else { batch_size };
        // A settings change drops the backlog: it may name another model or chunking
        if backlog.as_ref().is_some_and(|(b, found_with)| b.jobs.is_empty() || *found_with != settings) {
            backlog = None;
        }
        let found = match backlog.take() {
            Some(work) => Ok(Ok(Some(work.0))),
            None => {
                let settings = settings.clone();
                tokio::task::spawn_blocking(move || {
                    let models = source_models(&settings);
                    if models.is_empty() {
                        return Err(());
                    }
                    Ok(next_batch(&settings, &models))
                })
                .await
            }
        };
        let mut work = match found {
            Ok(Ok(Some(work))) => work,
            Ok(Err(())) => {
                set_state("no_model");
                tokio::time::sleep(TICK * 5).await;
                continue;
            }
            _ => {
                set_state("idle");
                tokio::time::sleep(TICK).await;
                continue;
            }
        };
        set_state("working");
        let take = batch_size.min(room).max(1).min(work.jobs.len());
        let batch = Batch { session: work.session.clone(), model: work.model.clone(), key: work.key.clone(), jobs: work.jobs.drain(..take).collect() };
        backlog = Some((work, settings.clone()));
        let started = Instant::now();
        let texts: Vec<String> = batch.jobs.iter().map(|j| j.text.clone()).collect();
        let kept = match crate::handlers::embeddings::embed_each(&host, &batch.model, texts).await {
            Ok(vectors) => keep(&batch, vectors, &settings).await,
            Err(e) => Err(e),
        };
        match kept {
            Ok(n) => {
                failed = None;
                window.1 += n as u32;
                let mut q = queue();
                q.status.texts_embedded += n as u64;
                q.status.batches += 1;
                q.status.last_batch_ms = started.elapsed().as_millis() as u64;
            }
            Err(e) => {
                backlog = None;
                let failures = failed.as_ref().map_or(1, |(n, ..)| n + 1);
                let rest = rest_after(failures);
                failed = Some((failures, Instant::now() + rest, batch.key.clone(), settings.clone()));
                tracing::warn!("⚠️ [Embeddings] Batch of {} texts not embedded with {}; next try in {} s: {:#}", batch.jobs.len(), batch.model.id, rest.as_secs(), e);
                let mut q = queue();
                q.status.errors += 1;
                q.status.last_error = Some(format!("{:#}", e));
            }
        }
    }
}

/// Writes the vectors of a batch into its session and marks the texts the model refused; returns how
/// many vectors were written
async fn keep(batch: &Batch, vectors: Vec<anyhow::Result<Vec<f32>>>, settings: &EmbeddingSettings) -> anyhow::Result<usize> {
    anyhow::ensure!(vectors.len() == batch.jobs.len(), "the model returned another number of vectors");
    let mut events = Vec::new();
    for (job, vector) in batch.jobs.iter().zip(vectors) {
        match vector {
            Ok(vector) => events.push(job.event(&batch.key, &vector, settings)),
            Err(e) => {
                tracing::warn!("⚠️ [Embeddings] Text {} (part {}) of session {} left out, {} cannot embed it: {:#}", job.target, job.chunk, batch.session, batch.model.id, e);
                let mut q = queue();
                q.status.errors += 1;
                q.status.last_error = Some(format!("{:#}", e));
                q.refused.insert(refusal(&batch.session, &batch.key, &job.text));
            }
        }
    }
    if events.is_empty() {
        return Ok(0);
    }
    let session = batch.session.clone();
    tokio::task::spawn_blocking(move || {
        let store = store_for(&session);
        let written = store.append(&session, events)?;
        store.sync(&session)?;
        Ok(written.len())
    })
    .await?
}

/// The model key serving each (session, current key, source), by the session's last seq: working it
/// out reads every embeddable text of the log, so it is done once per change of the session
static SERVING: LazyLock<Mutex<HashMap<(String, String, Source), (u64, String)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Indexes kept between searches: (session, model key) → (last seq, index, last use)
static CACHE: LazyLock<Mutex<HashMap<(String, String), (u64, Arc<Index>, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Keeps the cache under `cache_mb`, dropping the least recently used indexes first
fn trim_cache(cache_mb: u64) {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let limit = cache_mb as usize * 1024 * 1024;
    let mut total: usize = cache.values().map(|(_, i, _)| i.ram_bytes()).sum();
    while total > limit {
        let Some(oldest) = cache.iter().min_by_key(|(_, (_, _, used))| *used).map(|(k, _)| k.clone()) else { break };
        if let Some((_, index, _)) = cache.remove(&oldest) {
            total -= index.ram_bytes();
            SERVING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(session, _, _), _| *session != oldest.0);
        }
    }
}

/// The scope and options of a search
#[derive(Debug, Clone, Default)]
pub struct SearchScope {
    /// The caller (directory user id); sessions it may not open are left out
    pub user: String,
    /// The caller's notes user (None: the Engine's own user)
    pub notes_user: Option<String>,
    pub session: Option<String>,
    pub project: Option<String>,
    pub org: Option<String>,
    pub filter: Filter,
    pub k: usize,
    pub min_score: f32,
}

/// A search result with its text
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    #[serde(flatten)]
    pub hit: Hit,
    pub model: String,
    pub text: Option<String>,
    /// The note or fact a memory hit is (`ref` of the item)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

/// Errors of a search a caller can act on
#[derive(Debug)]
pub enum SearchError {
    NoModel,
    Embed(String),
}

/// Searches every session of the scope: for each model the requested sources use, the query is
/// embedded once and compared with the sessions' vectors of that model (the old model's while a
/// new one reindexes, `switch_at_coverage`); with `search.backend_native` a store that can search
/// itself is asked first.
pub async fn search(host: &cluaiz_runtime::EngineHost, query: &str, scope: SearchScope) -> Result<Vec<Found>, SearchError> {
    let settings = cluaiz_core::Settings::current().embeddings;
    let models = {
        let settings = settings.clone();
        tokio::task::spawn_blocking(move || source_models(&settings)).await.unwrap_or_default()
    };
    let wanted: Vec<Source> = if scope.filter.sources.is_empty() { Source::ALL.to_vec() } else { scope.filter.sources.clone() };
    let mut by_model: HashMap<String, (ModelRegistryEntry, Vec<Source>)> = HashMap::new();
    for source in wanted {
        if let Some((entry, key)) = models.get(&source) {
            by_model.entry(key.clone()).or_insert_with(|| (entry.clone(), Vec::new())).1.push(source);
        }
    }
    if by_model.is_empty() {
        return Err(SearchError::NoModel);
    }
    let mut found = Vec::new();
    for (key, (entry, sources)) in by_model {
        let vector = crate::handlers::embeddings::embed_texts(host, &entry, vec![query.to_string()])
            .await
            .map_err(|e| SearchError::Embed(format!("{:#}", e)))?
            .pop()
            .ok_or_else(|| SearchError::Embed("no vector".into()))?;
        let (settings2, scope2, sources2) = (settings.clone(), scope.clone(), sources.clone());
        let (part, older) = tokio::task::spawn_blocking(move || search_model(&settings2, &scope2, &sources2, &key, &vector, None)).await.map_err(|e| SearchError::Embed(e.to_string()))?.map_err(|e| SearchError::Embed(e.to_string()))?;
        found.extend(part);
        // Sessions where a new model is still reindexing answer with the old model's vectors and a
        // query embedded by that model, when it is still installed
        for (old_key, sessions) in older {
            let Some(old) = installed_with_key(&old_key) else { continue };
            let Ok(Some(vector)) = crate::handlers::embeddings::embed_texts(host, &old, vec![query.to_string()]).await.map(|mut v| v.pop()) else { continue };
            let (settings2, scope2, sources2) = (settings.clone(), scope.clone(), sources.clone());
            let (part, _) = tokio::task::spawn_blocking(move || search_model(&settings2, &scope2, &sources2, &old_key, &vector, Some(&sessions))).await.map_err(|e| SearchError::Embed(e.to_string()))?.map_err(|e| SearchError::Embed(e.to_string()))?;
            found.extend(part);
        }
    }
    found.sort_by(|a, b| b.hit.score.partial_cmp(&a.hit.score).unwrap_or(std::cmp::Ordering::Equal));
    found.truncate(scope.k);
    Ok(found)
}

/// The installed embedding model whose vectors have this key
fn installed_with_key(key: &str) -> Option<ModelRegistryEntry> {
    let id = key.rsplit_once('@')?.0;
    semantic::embedding_model(id).filter(|entry| semantic::model_key(entry) == key)
}

/// The sessions a search may read, with their headers
fn sessions_in(scope: &SearchScope) -> Vec<SessionHeader> {
    use cluaiz_agents::memory::directory;
    let mut headers = cluaiz_agents::memory::all_sessions(scope.project.as_deref());
    headers.retain(|h| {
        let memory = h.kind.as_deref() == Some(embeddings::MEMORY_KIND);
        // The notes session holds every user's notes: each hit is checked against its note below
        (memory && h.id == embeddings::NOTES_SESSION || directory::may_open(h, &scope.user))
            && scope.session.as_deref().is_none_or(|s| h.id == s)
            && scope.org.as_deref().is_none_or(|org| directory::org_of(h) == org)
    });
    headers
}

/// Whether `user` may read the note where it is kept: a note of one chat goes to those who may open the chat
fn may_read(note: &cluaiz_agents::memory::notes::Note, user: &str) -> bool {
    use cluaiz_agents::memory::directory;
    if note.scope != "session" {
        return true;
    }
    let Some(chat) = note.owner.as_deref() else { return false };
    match store_for(chat).header(chat) {
        // A chat without a header is the local user's
        Ok(header) => directory::may_open(&header.unwrap_or_default(), user),
        Err(e) => {
            tracing::warn!("⚠️ [Embeddings] The chat of note {} could not be read: {:#}", note.id, e);
            false
        }
    }
}

/// Old model key → sessions still served by it
type Older = HashMap<String, HashSet<String>>;

/// Searches the scope's sessions with a query vector of `wanted_key`. With `only`, just those
/// sessions, with `wanted_key` as it is; without, each session's serving key per source is checked
/// and sessions served by an older key are returned for a second pass.
fn search_model(settings: &EmbeddingSettings, scope: &SearchScope, sources: &[Source], wanted_key: &str, vector: &[f32], only: Option<&HashSet<String>>) -> anyhow::Result<(Vec<Found>, Older)> {
    let filter = Filter { sources: sources.to_vec(), since: scope.filter.since.clone() };
    let mut headers = sessions_in(scope);
    if let Some(only) = only {
        headers.retain(|h| only.contains(&h.id));
    }
    let mut older: Older = HashMap::new();
    let notes = cluaiz_agents::memory::notes::NoteStore::shared().all()?;
    let note_visible = |id: &str| notes.iter().any(|n| n.id == id && n.is_live() && n.belongs_to(scope.notes_user.as_deref()) && may_read(n, &scope.user));
    let mut found = Vec::new();
    let mut native_done: HashSet<String> = HashSet::new();
    if settings.search.backend_native && only.is_none() && !headers.is_empty() {
        // Not the notes: a store does not know which of them the caller may read
        let ids: Vec<String> = headers.iter().map(|h| h.id.clone()).filter(|id| id != embeddings::NOTES_SESSION).collect();
        let query = VectorQuery { sessions: ids.clone(), model: wanted_key.to_string(), vector: vector.to_vec(), filter: filter.clone(), min_score: scope.min_score, k: scope.k };
        match ids.first().map_or(Ok(None), |id| store_for(id).vector_search(&query)) {
            Ok(Some(hits)) => {
                native_done.extend(ids);
                found.extend(hits.into_iter().map(|hit| Found { hit, model: wanted_key.to_string(), text: None, item: None }));
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("⚠️ [Embeddings] The store's own search failed ({:#}); the Engine searches", e),
        }
    }
    for header in headers.iter().filter(|h| !native_done.contains(&h.id)) {
        let store = store_for(&header.id);
        let Ok(log) = store.read_shared(&header.id) else { continue };
        let events = &log.events;
        let agent = header.kind.as_deref() == Some("agent");
        let last = events.last().map_or(0, |e| e.seq);
        // The model key per source in this session (the old one while a new one reindexes)
        let mut keys: HashMap<String, Vec<Source>> = HashMap::new();
        for source in sources {
            let key = if only.is_some() {
                wanted_key.to_string()
            } else {
                let slot = (header.id.clone(), wanted_key.to_string(), *source);
                let known = SERVING.lock().unwrap_or_else(|e| e.into_inner()).get(&slot).filter(|(seq, _)| *seq == last).map(|(_, k)| k.clone());
                known.unwrap_or_else(|| {
                    let key = embeddings::active_model(events, settings, agent, *source, wanted_key);
                    SERVING.lock().unwrap_or_else(|e| e.into_inner()).insert(slot, (last, key.clone()));
                    key
                })
            };
            keys.entry(key).or_default().push(*source);
        }
        for (key, key_sources) in keys {
            if key != wanted_key {
                // An older model's vectors need a query of that model: they are not comparable
                older.entry(key).or_default().insert(header.id.clone());
                continue;
            }
            let index = {
                let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
                let slot = (header.id.clone(), key.clone());
                match cache.get_mut(&slot) {
                    Some((seq, index, used)) if *seq == last => {
                        *used = Instant::now();
                        index.clone()
                    }
                    _ => {
                        let index = Arc::new(Index::build(&header.id, events, &key));
                        cache.insert(slot, (last, index.clone(), Instant::now()));
                        index
                    }
                }
            };
            let filter = Filter { sources: key_sources, since: filter.since.clone() };
            // The item (note id, fact or file, document ref) each memory or document vector is of
            let memory_items = {
                let mut by_id = HashMap::new();
                for source in [Source::Note, Source::Fact, Source::Document].into_iter().filter(|s| filter.sources.contains(s)) {
                    for (r, (id, _)) in embeddings::live_items(events, source) {
                        by_id.insert(id, r);
                    }
                }
                Some(by_id)
            };
            for hit in embeddings::search(std::slice::from_ref(&index), &key, vector, &filter, scope.min_score, scope.k * 4) {
                let item = memory_items.as_ref().and_then(|m| m.get(&hit.target).cloned());
                if header.id == embeddings::NOTES_SESSION && !item.as_deref().is_some_and(note_visible) {
                    continue;
                }
                let text = events.iter().find(|e| e.id == hit.target).and_then(|e| {
                    let mut one = [e.clone()];
                    embeddings::resolve_texts(&*store, &header.id, &mut one);
                    embeddings::chunk_text(&one[0], settings, agent, hit.chunk)
                });
                found.push(Found { hit, model: key.clone(), text, item });
            }
        }
    }
    trim_cache(settings.search.cache_mb);
    Ok((found, older))
}

/// Coverage of one session: per source, the model key in use, its chunks and how many have vectors
pub fn session_coverage(session: &str) -> anyhow::Result<serde_json::Value> {
    let settings = cluaiz_core::Settings::current().embeddings;
    let models = source_models(&settings);
    let store = store_for(session);
    let header = store.header(session)?;
    let agent = header.as_ref().and_then(|h| h.kind.as_deref()) == Some("agent");
    let mut events = store.read(session)?.events;
    embeddings::resolve_texts(&*store, session, &mut events);
    let mut out = serde_json::Map::new();
    for source in Source::ALL {
        let Some((_, key)) = models.get(&source) else { continue };
        let (total, covered) = embeddings::coverage(&events, &settings, agent, source, key);
        if total > 0 {
            out.insert(
                source.as_str().into(),
                serde_json::json!({ "model": key, "serving": embeddings::active_model(&events, &settings, agent, source, key), "chunks": total, "embedded": covered }),
            );
        }
    }
    Ok(serde_json::Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(text: &str) -> embeddings::Job {
        embeddings::Job { target: "ev_1".into(), source: Source::Chat, chunk: 0, chunks: 1, text: text.into() }
    }

    #[test]
    fn a_refused_text_is_left_out_until_it_or_the_model_changes() {
        let mut q = Queue { status: QueueStatus::default(), done: HashMap::new(), refused: HashSet::new() };
        q.refused.insert(refusal("s", "m1", "bad"));
        let open = |session: &str, key: &str| {
            let keys = HashMap::from([(Source::Chat, key.to_string())]);
            q.open(session, vec![job("good"), job("bad"), job("bad, changed")], &keys).into_iter().map(|j| j.text).collect::<Vec<_>>()
        };
        assert_eq!(open("s", "m1"), ["good", "bad, changed"]);
        assert_eq!(open("s", "m2").len(), 3);
        assert_eq!(open("other", "m1").len(), 3);
    }

    #[test]
    fn failures_in_a_row_wait_longer_up_to_a_limit() {
        let waits: Vec<u64> = [1, 2, 3, 9, 100].into_iter().map(|n| rest_after(n).as_secs()).collect();
        assert_eq!(waits, [10, 20, 40, 2560, 2560]);
    }

    /// Notes are kept together, whoever wrote them and wherever: each is given only to those who may read its chat
    #[test]
    fn a_note_of_a_chat_is_found_only_by_who_may_open_the_chat() {
        const NAME: &str = "handlers::embedding_index::tests::a_note_of_a_chat_is_found_only_by_who_may_open_the_chat";
        use cluaiz_agents::memory::{directory, notes::NoteStore, HeaderChange};
        if std::env::var("CLUAIZ_NOTES_CHILD").is_err() {
            let home = tempfile::tempdir().unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap()).args([NAME, "--exact", "--nocapture"]).env("CLUAIZ_HOME", home.path()).env("CLUAIZ_NOTES_CHILD", "1").output().unwrap();
            let out = String::from_utf8_lossy(&child.stdout);
            assert!(child.status.success() && out.contains("1 passed"), "{out}\n{}", String::from_utf8_lossy(&child.stderr));
            return;
        }
        for user in ["u_token_ann", "u_token_bob"] {
            directory::ensure_user(user).unwrap();
        }
        store_for("s_ann").set_header("s_ann", HeaderChange { owner: Some(Some("u_token_ann".into())), ..Default::default() }).unwrap();
        let add = |text: &str, scope: &str, owner: Option<&str>| NoteStore::shared().add(text, scope, owner, "active", false, "user", Vec::new(), 0).unwrap().id;
        let notes = [add("chat of Ann", "session", Some("s_ann")), add("a chat without a header", "session", Some("s_old")), add("for all", "global", None)];
        let items: Vec<_> = notes.iter().map(|id| (id.clone(), format!("text of {id}"))).collect();
        let store = store_for(embeddings::NOTES_SESSION);
        let events = embeddings::sync_items(&*store, embeddings::NOTES_SESSION, Source::Note, &items, None).unwrap();
        let mut settings = EmbeddingSettings { enabled: true, ..Default::default() };
        settings.sources.note.enabled = true;
        let made: Vec<_> = embeddings::pending(&events, &settings, false, |_| Some("m@1".into())).iter().map(|job| job.event("m@1", &[1.0, 0.0], &settings)).collect();
        store.append(embeddings::NOTES_SESSION, made).unwrap();
        let found = |user: &str| {
            let filter = Filter { sources: vec![Source::Note], since: None };
            let scope = SearchScope { user: user.into(), notes_user: None, session: None, project: None, org: None, filter, k: 10, min_score: 0.0 };
            let (found, _) = search_model(&settings, &scope, &[Source::Note], "m@1", &[1.0, 0.0], None).unwrap();
            let mut ids: Vec<_> = found.into_iter().filter_map(|hit| hit.item).collect();
            ids.sort();
            ids
        };
        let [ann, old, all] = notes;
        assert_eq!(found("u_token_ann"), [ann.clone(), all.clone()]);
        assert_eq!(found("u_token_bob"), [all.clone()]);
        assert_eq!(found(directory::LOCAL_USER), [old, all]);
    }
}
