//! Meaning-based matching of notes and project facts, with an installed embedding model.
//!
//! Which model: the `embeddings` settings (`model`, or the source's own `sources.<source>.model`;
//! "auto" is the installed embedding model, the first by id when there are several). Notes and facts
//! are items of memory sessions (`cluaiz_agents::memory::embeddings`), kept in whichever store the
//! session uses; each is embedded once and its vector is an `embedding` event there. A message costs
//! one embedding plus the matched items the background queue has not reached yet. Whenever the
//! model is missing, busy or fails, the callers fall back to word matching, so memory never stops.

use crate::state::AppState;
use cluaiz_agents::memory::embeddings::{self, Index, Source};
use cluaiz_core::EmbeddingSettings;
use cluaiz_models::types::manifest::ModelRegistryEntry;

/// The installed embedding model a choice names: "auto" (the first by id) or an id
pub fn embedding_model(choice: &str) -> Option<ModelRegistryEntry> {
    let choice = choice.trim();
    let registry = cluaiz_models::registry::InstalledStateRegistry::load();
    let usable = |entry: &&ModelRegistryEntry| crate::handlers::embeddings::is_embedding_model(entry) && entry.primary_path().is_some_and(|p| p.is_file());
    if !choice.is_empty() && !choice.eq_ignore_ascii_case("auto") {
        return registry.installed_models.get(choice).filter(usable).cloned();
    }
    let mut found: Vec<&ModelRegistryEntry> = registry.installed_models.values().filter(usable).collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found.first().map(|entry| (*entry).clone())
}

/// The model a source is embedded with, when the source is on and the model is installed
pub fn source_model(settings: &EmbeddingSettings, source: Source) -> Option<ModelRegistryEntry> {
    (settings.enabled && source.settings(settings).enabled).then(|| embedding_model(source.model(settings))).flatten()
}

/// The vectors' model key of an installed model (id and file size)
pub fn model_key(entry: &ModelRegistryEntry) -> String {
    let bytes = entry.primary_path().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
    embeddings::model_key(&entry.id, bytes)
}

/// The saved context policy, for a caller without a request (the terminal agent)
pub fn saved_policy() -> cluaiz_context::Policy {
    super::context_plan::policy(None)
}

/// The items of one memory session to match against
pub struct Items {
    pub session: String,
    pub source: Source,
    /// Every live item, `(ref, text)`, of the refs that start with `prefix`: items of that prefix
    /// not in it leave the session
    pub all: Vec<(String, String)>,
    pub prefix: &'static str,
}

/// [`similarities_with`] on this Engine's own hosts
pub async fn similarities(state: &AppState, items: Items, query: &str, refs: &[String]) -> Option<Vec<f32>> {
    let host = state.host.clone();
    similarities_with(&cluaiz_core::Settings::current().embeddings, items, query, refs, |entry, texts| async move {
        crate::handlers::embeddings::embed_texts(&host, &entry, texts).await
    })
    .await
}

/// Similarity (cosine) of `query` to each item of `refs`, after bringing the memory session in line
/// with `items.all`; items of `refs` without a vector yet are embedded now with `embed` (this
/// process's hosts, or a running server). None when the source is off, there is no embedding model
/// or it could not run (the caller matches by words).
pub async fn similarities_with<F, Fut>(settings: &EmbeddingSettings, items: Items, query: &str, refs: &[String], embed: F) -> Option<Vec<f32>>
where
    F: FnOnce(ModelRegistryEntry, Vec<String>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Vec<Vec<f32>>>>,
{
    let entry = source_model(settings, items.source)?;
    let key = model_key(&entry);
    let Items { session, source, all, prefix } = items;
    let started = std::time::Instant::now();
    let wanted: std::collections::HashSet<String> = refs.iter().cloned().collect();
    let synced = {
        let (session, settings, key) = (session.clone(), settings.clone(), key.clone());
        tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            let store = cluaiz_agents::memory::store_for(&session);
            let events = embeddings::sync_items(&*store, &session, source, &all, Some(prefix))?;
            let live = embeddings::live_items(&events, source);
            let targets: std::collections::HashSet<String> = live.iter().filter(|(r, _)| wanted.contains(*r)).map(|(_, (id, _))| id.clone()).collect();
            let jobs: Vec<embeddings::Job> =
                embeddings::pending(&events, &settings, false, |s| (s == source).then(|| key.clone())).into_iter().filter(|j| targets.contains(&j.target)).collect();
            Ok((events, jobs))
        })
        .await
    };
    let (mut events, jobs) = match synced {
        Ok(Ok(found)) => found,
        Ok(Err(e)) => {
            tracing::warn!("⚠️ [Memory] {} items not matched by meaning ({:#}); matching by words", source.as_str(), e);
            return None;
        }
        Err(_) => return None,
    };
    let mut texts: Vec<String> = jobs.iter().map(|j| j.text.clone()).collect();
    texts.push(query.to_string());
    let mut made = match embed(entry.clone(), texts).await {
        Ok(made) => made,
        Err(e) => {
            tracing::warn!("⚠️ [Memory] Embedding model {} not used ({:#}); matching by words", entry.id, e);
            return None;
        }
    };
    let query_vector = made.pop()?;
    if !jobs.is_empty() {
        let new: Vec<_> = jobs.iter().zip(&made).map(|(job, vector)| job.event(&key, vector, settings)).collect();
        let session = session.clone();
        match tokio::task::spawn_blocking(move || cluaiz_agents::memory::store_for(&session).append(&session, new)).await {
            Ok(Ok(written)) => events.extend(written),
            Ok(Err(e)) => tracing::warn!("⚠️ [Memory] Could not keep {} vectors: {:#}", source.as_str(), e),
            Err(_) => {}
        }
    }
    let index = Index::build(&session, &events, &key);
    tracing::debug!("🧭 [Memory] {} {} items matched with {} ({} embedded) in {} ms", refs.len(), source.as_str(), entry.id, jobs.len(), started.elapsed().as_millis());
    Some(embeddings::item_scores(&index, &events, source, &query_vector, refs))
}

/// The items with a similarity from `floor_pct`, most alike first, at most `limit`
pub fn top<T>(items: Vec<T>, scores: &[f32], floor_pct: u8, limit: usize) -> Vec<T> {
    let mut scored: Vec<(f32, T)> = scores.iter().copied().zip(items).filter(|(score, _)| *score * 100.0 >= floor_pct as f32).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(limit).map(|(_, item)| item).collect()
}

/// The memory items of a project's live facts: `(fact:<path>, text)`
pub fn fact_items(workspace: &cluaiz_agents::workspace::Workspace) -> Items {
    use cluaiz_agents::memory::notes::FACT_PREFIX;
    let all = workspace
        .memory
        .iter()
        .filter(|item| item.superseded_by.is_none())
        .map(|item| (format!("{FACT_PREFIX}{}", item.path.display()), item.body().unwrap_or_default().trim().to_string()))
        .collect();
    Items { session: embeddings::project_session(&workspace.root), source: Source::Fact, all, prefix: FACT_PREFIX }
}

/// The project's live facts that may be about the same thing as `text`, by meaning, most alike
/// first; word matching when there is no embedding model or it could not run. A project without
/// facts loads no model. `name` is the new fact's name, if it has one: a fact of that name counts
/// whatever its words are.
pub async fn similar_facts_with<'a, F, Fut>(
    policy: &cluaiz_context::Policy,
    settings: &EmbeddingSettings,
    workspace: &'a cluaiz_agents::workspace::Workspace,
    name: &str,
    text: &str,
    limit: usize,
    embed: F,
) -> Vec<&'a cluaiz_agents::workspace::Item>
where
    F: FnOnce(ModelRegistryEntry, Vec<String>) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Vec<Vec<f32>>>>,
{
    use cluaiz_agents::workspace::memory;
    let facts: Vec<&cluaiz_agents::workspace::Item> = workspace.memory.iter().filter(|item| item.superseded_by.is_none()).collect();
    if facts.is_empty() {
        return Vec::new();
    }
    let items = fact_items(workspace);
    let refs: Vec<String> = items.all.iter().map(|(r, _)| r.clone()).collect();
    match similarities_with(settings, items, text, &refs, embed).await {
        Some(scores) => {
            let mut chosen = top(facts, &scores, policy.notes_similar_pct, limit);
            if let Some(same) = (!name.is_empty()).then(|| memory::live(workspace, name)).flatten() {
                chosen.retain(|item| !std::ptr::eq(*item, same));
                chosen.insert(0, same);
                chosen.truncate(limit);
            }
            chosen
        }
        None => memory::similar(workspace, name, text, limit),
    }
}
