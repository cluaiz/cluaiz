//! `embeddings.*`: search by meaning over sessions, notes, project facts and documents; the vectors of
//! an event; the queue's state and coverage; reindexing; documents kept for search. Vectors are
//! `embedding` events in the session logs (`cluaiz_agents::memory::embeddings`); the queue and
//! search are `crate::handlers::embedding_index`.

use super::sessions::{gate, gate_write, user_of};
use crate::cep::CallCtx;
use crate::handlers::embedding_index::{self, SearchError, SearchScope};
use cluaiz_agents::memory::embeddings::{self, Filter, Source};
use cluaiz_agents::memory::store_for;
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    /// The text to search for, 1 to 8000 characters
    query: String,
    /// Results, 1 to 100 (default `embeddings.search.k`)
    #[serde(default)]
    k: Option<usize>,
    /// Only these sources: chat, summary, tool, note, fact, agent, document (default: all that are on)
    #[serde(default)]
    sources: Vec<String>,
    /// Only this session
    #[serde(default)]
    session_id: Option<String>,
    /// Only the sessions of this project
    #[serde(default)]
    project_id: Option<String>,
    /// Only the sessions of this organisation
    #[serde(default)]
    org_id: Option<String>,
    /// Only vectors written at or after this time (RFC 3339)
    #[serde(default)]
    since: Option<String>,
    /// Lowest similarity, -1 to 1 (default `embeddings.search.min_score`)
    #[serde(default)]
    min_score: Option<f32>,
    /// The notes of this user of an app (as the chat request's `user`); without it, the Engine's own user's
    #[serde(default)]
    user: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Get {
    /// The session the event belongs to
    session_id: String,
    /// The event whose vectors are wanted
    target: String,
    /// Include the vectors' numbers (default false)
    #[serde(default)]
    include_vector: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Status {
    /// Coverage of this session per source
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reindex {
    /// Only this session; without it, every session
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutDocument {
    /// The session the document is kept in
    session_id: String,
    /// The document's own key in the session (a file name, a URL); the same key replaces its text
    #[serde(rename = "ref")]
    reference: String,
    /// The document's text, 1 to 4,000,000 characters (an extraction from `/v1/files/ingest`)
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveDocument {
    /// The session the document is kept in
    session_id: String,
    /// The document's key given to `embeddings.put_document`
    #[serde(rename = "ref")]
    reference: String,
}

fn store_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("session_store_unavailable", format!("The session's store could not be reached: {e}"))
}

fn parse_sources(names: &[String]) -> Result<Vec<Source>, CepError> {
    names
        .iter()
        .map(|n| {
            Source::parse(n.trim())
                .ok_or_else(|| CepError::invalid_params("`sources` are chat, summary, tool, note, fact, agent or document", vec![json!({ "path": "sources", "message": n })], None))
        })
        .collect()
}

const MAX_DOCUMENT_CHARS: usize = 4_000_000;

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "embeddings.search",
            Meta::new(Scope::Read, "Sessions, notes, project facts and documents most alike a text, by meaning, best first; only what the caller may open")
                .error(-32602, "invalid_params", "`query` is empty or too long, `k` is out of range, or a source is unknown")
                .error(-32010, "embedding_model_missing", "No installed embedding model for the requested sources")
                .error(-32010, "embedding_failed", "The embedding model could not embed the query")
                .example(
                    json!({ "query": "which port do deploys use?", "k": 3 }),
                    json!({ "results": [{ "session": "s_20261205_101500_ab12", "target": "ev_1f2e", "chunk": 0, "source": "chat", "score": 0.82, "model": "embeddinggemma-300m@313524224", "text": "Deploys go to port 8011." }] }),
                ),
            |ctx: CallCtx, call: Call, p: Search| async move {
                let query = p.query.trim();
                if query.is_empty() || query.chars().count() > 8000 {
                    return Err(CepError::invalid_params("`query` must be 1 to 8000 characters", vec![json!({ "path": "query", "message": "length" })], None));
                }
                let settings = cluaiz_core::Settings::current().embeddings;
                let k = p.k.unwrap_or(settings.search.k);
                if !(1..=100).contains(&k) {
                    return Err(CepError::invalid_params("`k` must be 1 to 100", vec![json!({ "path": "k", "message": "range" })], None));
                }
                if let Some(session) = &p.session_id {
                    gate(&call, session).await?;
                }
                let scope = SearchScope {
                    user: user_of(&call),
                    notes_user: crate::handlers::chat::recall::note_user(p.user.as_deref()),
                    session: p.session_id,
                    project: p.project_id,
                    org: p.org_id,
                    filter: Filter { sources: parse_sources(&p.sources)?, since: p.since },
                    k,
                    min_score: p.min_score.unwrap_or(settings.search.min_score).clamp(-1.0, 1.0),
                };
                match embedding_index::search(&ctx.state.host, query, scope).await {
                    Ok(results) => Ok(json!({ "results": results })),
                    Err(SearchError::NoModel) => Err(CepError::unavailable("embedding_model_missing", "No installed embedding model for the requested sources (settings `embeddings.model`)")),
                    Err(SearchError::Embed(e)) => Err(CepError::unavailable("embedding_failed", format!("The query was not embedded: {e}"))),
                }
            },
        )
        .add(
            "embeddings.get",
            Meta::new(Scope::Read, "The vectors kept for one event of a session: model, dimensions, chunk, source and text hash of each, newest per chunk and model")
                .error(-32004, "session_not_found", "The caller may not open the session, or it does not exist")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "session_id": "s_20261205_101500_ab12", "target": "ev_1f2e" }),
                    json!({ "vectors": [{ "model": "embeddinggemma-300m@313524224", "chunk": 0, "chunks": 1, "dims": 768, "source": "chat", "hash": "8c3f1a2b4d5e6f70", "seq": 4, "live": true }] }),
                ),
            |_: CallCtx, call: Call, p: Get| async move {
                gate(&call, &p.session_id).await?;
                tokio::task::spawn_blocking(move || {
                    let events = store_for(&p.session_id).read(&p.session_id).map_err(store_error)?.events;
                    let dead = embeddings::dead_targets(&events);
                    let mut newest: std::collections::BTreeMap<(String, u64), Value> = Default::default();
                    for e in events.iter().filter(|e| e.kind == embeddings::KIND && e.str("target") == Some(p.target.as_str())) {
                        let chunk = e.data.get("chunk").and_then(Value::as_u64).unwrap_or(0);
                        let mut v = json!({
                            "model": e.str("model"), "chunk": chunk, "chunks": e.data.get("chunks"), "dims": e.data.get("dims"),
                            "source": e.str("source"), "hash": e.str("hash"), "seq": e.seq, "live": !dead.contains(p.target.as_str()),
                        });
                        if p.include_vector {
                            v["vector"] = json!(e.str("vec").zip(e.str("enc").and_then(embeddings::Encoding::parse)).and_then(|(t, enc)| embeddings::decode(t, enc)));
                        }
                        newest.insert((e.str("model").unwrap_or_default().to_string(), chunk), v);
                    }
                    Ok(json!({ "vectors": newest.into_values().collect::<Vec<_>>() }))
                })
                .await
                .map_err(|_| CepError::internal("embeddings.get"))?
            },
        )
        .add(
            "embeddings.status",
            Meta::new(Scope::Read, "The embedding settings in use, the model of each source, the background queue's counters, and with `session_id` that session's coverage per source")
                .error(-32004, "session_not_found", "The caller may not open the session, or it does not exist")
                .example(
                    json!({}),
                    json!({ "enabled": true, "sources": { "chat": { "enabled": true, "model": "embeddinggemma-300m@313524224" } }, "queue": { "running": true, "state": "idle", "texts_embedded": 120, "batches": 30, "errors": 0, "sessions_checked": 12, "sessions_waiting": 0 } }),
                ),
            |_: CallCtx, call: Call, p: Status| async move {
                if let Some(session) = &p.session_id {
                    gate(&call, session).await?;
                }
                tokio::task::spawn_blocking(move || {
                    let settings = cluaiz_core::Settings::current().embeddings;
                    let models = embedding_index::source_models(&settings);
                    let sources: serde_json::Map<String, Value> = Source::ALL
                        .into_iter()
                        .map(|s| (s.as_str().to_string(), json!({ "enabled": settings.enabled && s.settings(&settings).enabled, "choice": s.model(&settings), "model": models.get(&s).map(|(_, k)| k) })))
                        .collect();
                    let mut out = json!({ "enabled": settings.enabled, "sources": sources, "queue": embedding_index::queue_status() });
                    if let Some(session) = p.session_id {
                        out["session"] = embedding_index::session_coverage(&session).map_err(store_error)?;
                    }
                    Ok(out)
                })
                .await
                .map_err(|_| CepError::internal("embeddings.status"))?
            },
        )
        .add(
            "embeddings.reindex",
            Meta::new(Scope::Write, "The background queue reads these sessions again and embeds every text without a vector of its source's current model (after a model or settings change, nothing is needed: the queue notices)")
                .error(-32004, "session_not_found", "The caller may not open the session, or it does not exist")
                .example(json!({ "session_id": "s_20261205_101500_ab12" }), json!({ "sessions_marked": 1 })),
            |_: CallCtx, call: Call, p: Reindex| async move {
                match &p.session_id {
                    Some(session) => gate(&call, session).await?,
                    None if !call.principal.owner => return Err(CepError::forbidden("owner")),
                    None => {}
                }
                Ok(json!({ "sessions_marked": embedding_index::reindex(p.session_id.as_deref()) }))
            },
        )
        .add(
            "embeddings.put_document",
            Meta::new(Scope::Write, "Keeps a document's text in a session for search (source document): a new `ref` is added, the same `ref` with other text replaces it; the queue embeds it by sections")
                .error(-32602, "invalid_params", "`ref` or `text` is empty or too long")
                .error(-32004, "session_not_found", "The caller may not open the session, or it does not exist")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "s_20261205_101500_ab12", "ref": "handbook.pdf", "text": "# Leave\nTwenty days a year." }), json!({ "ref": "handbook.pdf", "event": "ev_77aa", "changed": true })),
            |_: CallCtx, call: Call, p: PutDocument| async move {
                if p.reference.trim().is_empty() || p.reference.len() > 512 || p.text.trim().is_empty() || p.text.chars().count() > MAX_DOCUMENT_CHARS {
                    return Err(CepError::invalid_params("`ref` must be 1 to 512 characters and `text` 1 to 4,000,000", Vec::new(), None));
                }
                gate_write(&call, &p.session_id).await?;
                tokio::task::spawn_blocking(move || {
                    let store = store_for(&p.session_id);
                    let before = embeddings::live_items(&store.read(&p.session_id).map_err(store_error)?.events, Source::Document).get(&p.reference).map(|(id, _)| id.clone());
                    let events = embeddings::sync_document(&*store, &p.session_id, &p.reference, Some(&p.text)).map_err(store_error)?;
                    let now = embeddings::live_items(&events, Source::Document).get(&p.reference).map(|(id, _)| id.clone());
                    Ok(json!({ "ref": p.reference, "event": now, "changed": before != now }))
                })
                .await
                .map_err(|_| CepError::internal("embeddings.put_document"))?
            },
        )
        .add(
            "embeddings.retract_document",
            Meta::new(Scope::Write, "Takes a document out of search: a `document.retracted` event; the log keeps its text")
                .error(-32004, "document_not_found", "The session has no live document with this `ref`")
                .error(-32004, "session_not_found", "The caller may not open the session, or it does not exist")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "s_20261205_101500_ab12", "ref": "handbook.pdf" }), json!({ "ref": "handbook.pdf", "removed": true })),
            |_: CallCtx, call: Call, p: RemoveDocument| async move {
                gate_write(&call, &p.session_id).await?;
                tokio::task::spawn_blocking(move || {
                    let store = store_for(&p.session_id);
                    let live = embeddings::live_items(&store.read(&p.session_id).map_err(store_error)?.events, Source::Document);
                    if !live.contains_key(&p.reference) {
                        return Err(CepError::not_found("document_not_found", format!("No document '{}' in this session", p.reference)));
                    }
                    embeddings::sync_document(&*store, &p.session_id, &p.reference, None).map_err(store_error)?;
                    Ok(json!({ "ref": p.reference, "removed": true }))
                })
                .await
                .map_err(|_| CepError::internal("embeddings.retract_document"))?
            },
        );
}
