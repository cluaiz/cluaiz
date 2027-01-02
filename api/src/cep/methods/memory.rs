//! `memory.*`: a session's event log, its Chat Map (cards), search over it, export and import, and
//! deleting a session's history with everything derived from it.

use crate::cep::{deletion, CallCtx};
use crate::handlers::chat::{authorize, context_plan, recall};
use cluaiz_agents::memory::{directory, store::SessionHeader};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use cluaiz_core::{DeleteError, DeleteMode};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

/// At most this many events in one import
const MAX_IMPORT_EVENTS: usize = 200_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SessionId {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteSession {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// `bin` or `permanent`; without it the setting `delete.mode` counts
    #[serde(default)]
    mode: Option<deletion::Mode>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Events {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// First seq to return (default 1)
    #[serde(default)]
    from_seq: Option<u64>,
    /// Most events to return (default 500, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Search {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Words to look for (matched against the cards' titles, keywords and text)
    query: String,
    /// Most results (default 5; at most 50 in a session, 20 across sessions)
    #[serde(default)]
    limit: Option<usize>,
    /// `session` (default), or `workspace` / `all` to search the other sessions (not with cross_chat: deny)
    #[serde(default)]
    scope: Option<String>,
    /// Only messages from this time: `YYYY-MM-DD` (start of that day on the Engine machine's
    /// clock), `YYYY-MM-DDTHH:MM` (that clock) or RFC 3339
    #[serde(default)]
    from: Option<String>,
    /// Only messages up to this time: `YYYY-MM-DD` (to the end of that day), `YYYY-MM-DDTHH:MM` or
    /// RFC 3339
    #[serde(default)]
    to: Option<String>,
    /// Only messages of this many hours before `to`, or before now without `to`
    #[serde(default)]
    within_hours: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Item {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// A reference from a search result, `m:<position>`
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Import {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// The events of `sessions.export` (or the `memory_events` an app collected)
    events: Vec<Value>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Revoke {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Only this tool; all of the session's grants when absent
    #[serde(default)]
    tool: Option<String>,
}

fn log_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("event_log_unreadable", format!("Could not read the session's event log: {e}"))
}

fn chat_map(session: &str) -> Result<std::sync::Arc<recall::ChatMap>, CepError> {
    recall::chat_map(session).ok_or_else(|| log_error("no Chat Map"))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "sessions.events",
            Meta::new(Scope::Read, "A session's event log, oldest first")
                .error(-32010, "event_log_unreadable", "The session's event log could not be read")
                .example(
                json!({ "session_id": "c1", "from_seq": 1, "limit": 2 }),
                json!({ "session_id": "c1", "total": 40, "skipped_lines": 0, "next_from_seq": 3,
                        "events": [{ "seq": 1, "kind": "message", "data": { "role": "user", "text": "Hi" } }] }),
            ),
            |_: CallCtx, call: Call, p: Events| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let log = cluaiz_agents::memory::store_for(&p.session_id).read(&p.session_id).map_err(log_error)?;
                let from = p.from_seq.unwrap_or(1);
                let limit = p.limit.unwrap_or(500).min(5000);
                let total = log.events.len();
                let events: Vec<_> = log.events.into_iter().filter(|e| e.seq >= from).take(limit).collect();
                let next = events.last().map(|e| e.seq + 1).filter(|_| events.len() == limit);
                Ok(json!({ "session_id": p.session_id, "total": total, "skipped_lines": log.skipped_lines, "events": events, "next_from_seq": next }))
            },
        )
        .add(
            "sessions.index",
            Meta::new(Scope::Read, "A session's cards (one per visible message, no text), episodes, tasks and graph")
                .error(-32010, "event_log_unreadable", "The session's event log could not be read")
                .example(
                json!({ "session_id": "c1" }),
                json!({ "session_id": "c1", "cards": [{ "pos": 0, "role": "user", "title": "Greeting" }], "episodes": [], "tasks": [], "graph": {} }),
            ),
            |_: CallCtx, call: Call, p: SessionId| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let map = chat_map(&p.session_id)?;
                let graph = cluaiz_context::memory::build_graph(&map.cards, &map.episodes);
                Ok(json!({ "session_id": p.session_id, "cards": map.cards, "episodes": map.episodes, "tasks": map.tasks, "graph": graph }))
            },
        )
        .add(
            "sessions.search",
            Meta::new(Scope::Read, "Messages of a session that fit a query, or text from the other sessions")
                .error(-32002, "forbidden", "`scope` workspace / all while `config` context `cross_chat` is deny (`data.needs: \"cross_chat\"`)")
                .error(-32602, "invalid_params", "`scope` is not session, workspace or all, or `from` / `to` is not a time or `from` is not before `to`")
                .error(-32010, "event_log_unreadable", "The session's event log could not be read")
                .example(
                json!({ "session_id": "c1", "query": "deploy port" }),
                json!({ "session_id": "c1", "query": "deploy port", "results": [{ "ref": "m:12", "score": 3.2, "why": ["port"], "card": {} }] }),
            ),
            |_: CallCtx, call: Call, p: Search| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let window = cluaiz_context::memory::window(p.from.as_deref(), p.to.as_deref(), p.within_hours, chrono::Utc::now())
                    .map_err(|e| CepError::invalid_params(e, Vec::new(), Some(json!({ "session_id": p.session_id, "query": p.query, "from": "2026-10-23", "to": "2026-10-23" }))))?;
                if let Some(scope @ ("workspace" | "all")) = p.scope.as_deref() {
                    if cluaiz_core::Settings::current().context.cross_chat == "deny" {
                        return Err(CepError::forbidden("cross_chat"));
                    }
                    let workspace = (scope == "workspace").then(recall::current_workspace);
                    let text = recall::search_other_chats(&p.query, &p.session_id, Some(&super::sessions::user_of(&call)), workspace.as_deref(), window, p.limit.unwrap_or(5).min(20));
                    return Ok(json!({ "session_id": p.session_id, "query": p.query, "scope": scope, "text": text }));
                }
                if p.scope.as_deref().is_some_and(|s| s != "session") {
                    return Err(CepError::invalid_params("`scope` is session, workspace or all", Vec::new(), None));
                }
                let map = chat_map(&p.session_id)?;
                let hits = cluaiz_context::memory::search(&map.cards, &map.index, &p.query, &HashSet::new(), window, p.limit.unwrap_or(5).min(50));
                let results: Vec<Value> = hits
                    .iter()
                    .map(|hit| {
                        let card = &map.cards[hit.card];
                        json!({ "ref": format!("m:{}", card.pos), "score": (hit.score * 100.0).round() / 100.0, "why": hit.why, "card": card })
                    })
                    .collect();
                Ok(json!({ "session_id": p.session_id, "query": p.query, "results": results }))
            },
        )
        .add(
            "sessions.item",
            Meta::new(Scope::Read, "The exact message behind a reference (m:<position>)")
                .error(-32602, "invalid_params", "`ref` does not look like m:<position>")
                .error(-32004, "message_not_found", "No visible message at that position")
                .error(-32010, "event_log_unreadable", "The session's event log could not be read")
                .example(
                json!({ "session_id": "c1", "ref": "m:12" }),
                json!({ "session_id": "c1", "ref": "m:12", "card": {}, "text": "The deploy server listens on port 8443." }),
            ),
            |_: CallCtx, call: Call, p: Item| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let Some(pos) = p.reference.strip_prefix("m:").and_then(|n| n.parse::<u64>().ok()) else {
                    return Err(CepError::invalid_params("A reference looks like m:<position>", Vec::new(), Some(json!({ "session_id": p.session_id, "ref": "m:12" }))));
                };
                let map = chat_map(&p.session_id)?;
                let i = map.cards.iter().position(|c| c.pos == pos).ok_or_else(|| CepError::not_found("message_not_found", "No visible message at that position"))?;
                Ok(json!({ "session_id": p.session_id, "ref": p.reference, "card": map.cards[i], "text": map.text(i) }))
            },
        )
        .add(
            "sessions.export",
            Meta::new(Scope::Read, "A session's events and cards, for an app's own store")
                .error(-32010, "event_log_unreadable", "The session's event log could not be read")
                .example(
                json!({ "session_id": "c1" }),
                json!({ "format": "cluaiz-session-export", "version": 1, "session_id": "c1", "events": [], "cards": [] }),
            ),
            |_: CallCtx, call: Call, p: SessionId| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let log = cluaiz_agents::memory::store_for(&p.session_id).read(&p.session_id).map_err(log_error)?;
                let cards = recall::chat_map(&p.session_id).map(|map| map.cards.clone()).unwrap_or_default();
                Ok(json!({ "format": "cluaiz-session-export", "version": 1, "session_id": p.session_id, "events": log.events, "cards": cards }))
            },
        )
        .add(
            "sessions.import",
            Meta::new(Scope::Write, "Gives back a session an app keeps itself (storage external), held in RAM only; allowed tools are not taken over")
                .no_mcp()
                .error(-32006, "too_large", "More than 200 000 events")
                .error(-32602, "invalid_params", "An event does not have the event shape of `sessions.export`")
                .example(
                json!({ "session_id": "c1", "events": [] }),
                json!({ "session_id": "c1", "storage": "external", "events": 0, "cards": 0 }),
            ),
            |_: CallCtx, call: Call, p: Import| async move {
                super::sessions::gate_write(&call, &p.session_id).await?;
                if p.events.len() > MAX_IMPORT_EVENTS {
                    return Err(CepError::too_large(MAX_IMPORT_EVENTS as u64, p.events.len() as u64));
                }
                let events: Vec<cluaiz_agents::memory::Event> = serde_json::from_value(Value::Array(p.events))
                    .map_err(|e| CepError::invalid_params(format!("Invalid event: {e}"), vec![json!({ "path": "events", "message": e.to_string() })], None))?;
                cluaiz_agents::memory::register_external(&p.session_id);
                let count = cluaiz_agents::memory::external::mem_store().load(&p.session_id, events);
                recall::forget(&p.session_id);
                let cards = recall::chat_map(&p.session_id).map_or(0, |map| map.cards.len());
                Ok(json!({ "session_id": p.session_id, "storage": "external", "events": count, "cards": cards }))
            },
        )
        .add(
            "sessions.delete",
            Meta::new(Scope::Write, "Deletes a session's event log, ledger, saved KV, context reports and Chat Map")
                .destructive()
                .error(-32010, "event_log_unreadable", "The session's event log could not be removed")
                .error(-32005, "no_bin", deletion::NO_BIN)
                .example(
                json!({ "session_id": "c1" }),
                json!({ "session_id": "c1", "events": { "files": 1, "bytes": 2048 }, "ledger": true, "saved_kv": true, "folder_removed": true, "went": "bin" }),
            ),
            |_: CallCtx, call: Call, p: DeleteSession| async move {
                super::sessions::gate_write(&call, &p.session_id).await?;
                delete_session(&p.session_id, p.mode.map(Into::into))
            },
        )
        .add(
            "sessions.grants",
            Meta::new(Scope::Read, "Tools the user allowed for this session, with minutes left").example(
                json!({ "session_id": "c1" }),
                json!({ "session_id": "c1", "grants": [{ "tool": "web-search", "minutes_left": 42 }] }),
            ),
            |_: CallCtx, call: Call, p: SessionId| async move {
                super::sessions::gate(&call, &p.session_id).await?;
                let grants: Vec<Value> =
                    authorize::grants_of(&p.session_id).into_iter().map(|(tool, minutes)| json!({ "tool": tool, "minutes_left": minutes })).collect();
                Ok(json!({ "session_id": p.session_id, "grants": grants }))
            },
        )
        .add(
            "sessions.revoke_grants",
            Meta::new(Scope::Write, "Asks again for this session's tools (or one tool)").example(
                json!({ "session_id": "c1", "tool": "web-search" }),
                json!({ "session_id": "c1", "removed": 1 }),
            ),
            |_: CallCtx, call: Call, p: Revoke| async move {
                super::sessions::gate_write(&call, &p.session_id).await?;
                let removed = authorize::revoke(&p.session_id, p.tool.as_deref());
                Ok(json!({ "session_id": p.session_id, "removed": removed }))
            },
        );
}

/// Deletes a session with everything of it: event log (in its store), ledger, saved KV, Chat Map,
/// approvals, context reports and its folder (blobs, agents, checkpoints), as `mode` says (none: the
/// setting). Used by `sessions.delete` and by the removal of a deleted organisation.
///
/// Into the bin goes the folder of a chat that is kept only in files and belongs to the machine's own
/// user; put back, it is a chat again. What is derived from it is made anew then.
pub(crate) fn delete_session(session: &str, mode: Option<DeleteMode>) -> Result<Value, CepError> {
    let header = cluaiz_agents::memory::store_for(session).header(session).map_err(log_error)?.unwrap_or_else(|| SessionHeader { id: session.into(), ..Default::default() });
    let folder = cluaiz_core::EnvironmentManager::current().session_dir(session);
    let mode = mode.or_else(|| (!only_files(session)).then_some(DeleteMode::Permanent));
    if mode == Some(DeleteMode::Bin) && !only_files(session) {
        return Err(deletion::failure(DeleteError::NoBin("the chat is not kept in files alone".into()), "no_bin"));
    }
    let own = directory::owner_of(&header) == directory::LOCAL_USER;
    if folder.is_dir() {
        cluaiz_core::check_bin(&folder, mode, own).map_err(|error| deletion::failure(error, "event_log_unreadable"))?;
    }
    // A cache, too large for a bin: it goes first in any case
    let kv = cluaiz_runtime::session_kv::delete(session);
    let mut events = (0, 0);
    let mut went = DeleteMode::Permanent;
    if folder.is_dir() && mode != Some(DeleteMode::Permanent) {
        let log = log_files(&folder);
        // Without a bin the files go below, one by one, as in every store
        let result = cluaiz_core::delete_with(&folder, mode, own, |_| Ok(()));
        went = result.map_err(|error| deletion::failure(error, "event_log_unreadable"))?;
        if went == DeleteMode::Bin { events = log; }
    }
    cluaiz_agents::memory::agents::delete_tree(session).map_err(log_error)?;
    cluaiz_agents::memory::activity::record(json!({
        "kind": "session_deleted", "session": session, "org": directory::org_of(&header), "user": directory::owner_of(&header),
    }));
    let left = cluaiz_agents::memory::store_for(session).delete_session(session).map_err(log_error)?;
    cluaiz_agents::ChatLedger::delete(session);
    cluaiz_agents::memory::app_index::forget(session);
    cluaiz_agents::memory::file_index::forget(session);
    cluaiz_agents::memory::lock::forget(&cluaiz_agents::memory::lock::Thing::Chat(session.into()));
    cluaiz_agents::workspace::artifacts::forget_chat(session);
    recall::forget(session);
    cluaiz_agents::memory::external::forget_external(session);
    authorize::forget(session);
    context_plan::forget_reports(session);
    // Everything else of the session is in its folder (blobs, agent checkpoints)
    if folder.exists() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    Ok(json!({
        "session_id": session,
        "events": { "files": left.files as u64 + events.0, "bytes": left.bytes + events.1 },
        "ledger": true,
        "saved_kv": kv,
        "folder_removed": !folder.exists(),
        "went": went.as_str(),
    }))
}

/// Whether the chat is nowhere but in the files of this machine
fn only_files(session: &str) -> bool {
    let place = cluaiz_agents::memory::backends::config::resolve_session(session);
    !cluaiz_agents::memory::external::is_external(session)
        && place.primary == cluaiz_agents::memory::backends::config::FILES && place.replicas.is_empty() && place.assets.is_none()
}

/// Number and size of the files of its log and header
fn log_files(folder: &std::path::Path) -> (u64, u64) {
    let ours = |name: &str| name == "session.json" || name == "events.jsonl" || name.starts_with("events-");
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| ours(&entry.file_name().to_string_lossy()));
    files.filter_map(|entry| entry.metadata().ok()).fold((0, 0), |(files, bytes), data| (files + 1, bytes + data.len()))
}
