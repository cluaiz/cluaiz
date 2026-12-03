//! `memory.*` for session lists and pages: session headers (title, project, the App's own fields), a page
//! of events from the end, the App's message view (`app.message` events) and session blobs. The session
//! lives in the stores its storage rule names (`storage.*`); these methods read and write there.

use crate::cep::CallCtx;
use cluaiz_agents::memory::{app_messages, store_for, SessionHeader, EventStore, HeaderChange, NewEvent};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// Largest blob in one call (bytes, before base64)
const MAX_BLOB: usize = 64 * 1024 * 1024;
/// Most messages in one `sessions.put_messages`
const MAX_MESSAGES: usize = 100_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Sessions {
    /// Only the sessions of this project
    #[serde(default)]
    project_id: Option<String>,
    /// Most sessions (default 500, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SessionId {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetHeader {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// New title; null clears it; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    title: Option<Option<String>>,
    /// The project the session belongs to; null: no project; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    project_id: Option<Option<String>>,
    /// The app's own fields for this session (pinned, tags, model, …), replaced whole; null clears
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<Value>")]
    app: Option<Option<Value>>,
}

/// A field that is present (even as null) becomes `Some`
fn some<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageParams {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Events before this seq; the newest when left out
    #[serde(default)]
    before_seq: Option<u64>,
    /// Most events (default 100, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Messages {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Most messages, counted from the end (all when left out)
    #[serde(default)]
    limit: Option<usize>,
    /// Skip this many of the newest messages first (older pages)
    #[serde(default)]
    offset: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutMessages {
    /// The session: the same value as `session_id` in chat completions
    session_id: String,
    /// Message objects, each with a string `id`: new ones are added, changed ones get a new version
    messages: Vec<Value>,
    /// The list is the whole session: messages missing from it are deleted from the view
    #[serde(default)]
    replace: bool,
    /// The same value on a retry: what the first try stored is not stored again
    #[serde(default)]
    write_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutBlob {
    /// The session the blob belongs to (its store keeps the blob)
    session_id: String,
    /// The bytes, base64
    base64: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetBlob {
    /// The session the blob belongs to
    session_id: String,
    /// `sha256:<hex>` from `sessions.put_blob` or an event
    #[serde(rename = "ref")]
    reference: String,
}

fn store_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("session_store_unavailable", format!("The session store could not be used: {e}"))
}

fn store(session: &str) -> Arc<dyn EventStore> {
    store_for(session)
}

fn header_json(header: &SessionHeader) -> Value {
    serde_json::to_value(header).unwrap_or(Value::Null)
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "sessions.list",
            Meta::new(Scope::Read, "Stored sessions (their headers), most recently updated first").example(
                json!({ "project_id": "office-report" }),
                json!({ "sessions": [{ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 }] }),
            ),
            |_: CallCtx, _: Call, p: Sessions| async move {
                let limit = p.limit.unwrap_or(500).min(5000);
                let sessions = tokio::task::spawn_blocking(move || cluaiz_agents::memory::all_sessions(p.project_id.as_deref()))
                    .await
                    .map_err(|_| CepError::internal("sessions.list"))?;
                let total = sessions.len();
                let sessions: Vec<Value> = sessions.iter().take(limit).map(header_json).collect();
                Ok(json!({ "sessions": sessions, "total": total }))
            },
        )
        .add(
            "sessions.header",
            Meta::new(Scope::Read, "A session's header: title, project, times, last seq and the app's own fields")
                .error(-32004, "session_not_found", "The session has no header and no events")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": null, "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 })),
            |_: CallCtx, _: Call, p: SessionId| async move {
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&session);
                    match store.header(&session).map_err(store_error)? {
                        Some(header) => Ok(header_json(&header)),
                        None => {
                            let last = store.last_seq(&session).map_err(store_error)?;
                            if last == 0 {
                                return Err(CepError::not_found("session_not_found", format!("No session '{session}'")));
                            }
                            Ok(json!({ "id": session, "last_seq": last }))
                        }
                    }
                })
                .await
                .map_err(|_| CepError::internal("sessions.header"))?
            },
        )
        .add(
            "sessions.set_header",
            Meta::new(Scope::Write, "Creates or changes a session's header (title, project, the app's own fields)")
                .idempotent(true)
                .error(-32602, "invalid_params", "`project_id` or the title is empty or too long")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "title": "Quarterly report", "project_id": "office-report" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "last_seq": 12 })),
            |_: CallCtx, _: Call, p: SetHeader| async move {
                if let Some(Some(project)) = &p.project_id {
                    if project.is_empty() || project.len() > 128 {
                        return Err(CepError::invalid_params("`project_id` is 1 to 128 characters", Vec::new(), None));
                    }
                }
                if p.title.as_ref().and_then(|t| t.as_ref()).is_some_and(|t| t.len() > 500) {
                    return Err(CepError::invalid_params("A title is at most 500 characters", Vec::new(), None));
                }
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    // The project decides the session's storage rule from now on
                    if let Some(project) = &p.project_id {
                        cluaiz_agents::memory::backends::config::set_route(&session, project.as_deref()).map_err(store_error)?;
                    }
                    let header = store(&session).set_header(&session, HeaderChange { title: p.title, project_id: p.project_id, app: p.app }).map_err(store_error)?;
                    Ok(header_json(&header))
                })
                .await
                .map_err(|_| CepError::internal("sessions.set_header"))?
            },
        )
        .add(
            "sessions.page",
            Meta::new(Scope::Read, "A page of a session's events from the end, oldest first within the page")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "session_id": "c1", "limit": 2 }),
                    json!({ "session_id": "c1", "more": true, "events": [{ "seq": 11, "kind": "message", "role": "user", "text": "Hi" }, { "seq": 12, "kind": "message", "role": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, _: Call, p: PageParams| async move {
                let limit = p.limit.unwrap_or(100).clamp(1, 5000);
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let page = store(&session).read_page(&session, p.before_seq, limit).map_err(store_error)?;
                    Ok(json!({ "session_id": session, "more": page.more, "events": page.events }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.page"))?
            },
        )
        .add(
            "sessions.messages",
            Meta::new(Scope::Read, "The app's messages of a session (newest version of each), oldest first; pages count from the end")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(
                    json!({ "session_id": "c1", "limit": 50 }),
                    json!({ "session_id": "c1", "total": 2, "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }, { "id": "m2", "sender": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, _: Call, p: Messages| async move {
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let log = store(&session).read_shared(&session).map_err(store_error)?;
                    let messages = app_messages::fold(&log.events);
                    let total = messages.len();
                    let end = total.saturating_sub(p.offset.unwrap_or(0));
                    let start = p.limit.map_or(0, |l| end.saturating_sub(l));
                    Ok(json!({ "session_id": session, "total": total, "messages": &messages[start..end] }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.messages"))?
            },
        )
        .add(
            "sessions.put_messages",
            Meta::new(Scope::Write, "Saves the app's messages of a session: new and changed ones become new events; nothing is rewritten")
                .idempotent(true)
                .error(-32602, "invalid_params", "A message has no string `id`, or an id is sent twice")
                .error(-32006, "too_large", "More than 100 000 messages")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }], "write_id": "w_81f2" }), json!({ "session_id": "c1", "written": 1, "total": 1 })),
            |_: CallCtx, _: Call, p: PutMessages| async move {
                if p.messages.len() > MAX_MESSAGES {
                    return Err(CepError::too_large(MAX_MESSAGES as u64, p.messages.len() as u64));
                }
                if let Some(id) = &p.write_id {
                    if !cluaiz_agents::memory::events::valid_client_id(id) || id.len() > 100 {
                        return Err(CepError::invalid_params("`write_id` is 1 to 100 visible characters without spaces", Vec::new(), None));
                    }
                }
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&session);
                    // A remote primary that is down cannot be read: the messages are queued whole
                    // (the outbox), deletions wait for the next save that can read the session
                    let (current, replace) = match store.read_shared(&session) {
                        Ok(log) => (app_messages::fold(&log.events), p.replace),
                        Err(e) => {
                            tracing::warn!("⚠️ [Memory] Session {} not readable now ({:#}); saving the messages as sent", session, e);
                            (Vec::new(), false)
                        }
                    };
                    let changes = app_messages::changes(&current, &p.messages, replace).map_err(|e| CepError::invalid_params(e, Vec::new(), None))?;
                    let events: Vec<NewEvent> = match &p.write_id {
                        Some(write) => changes.into_iter().enumerate().map(|(i, e)| e.with_id(format!("{write}:{i}"))).collect(),
                        None => changes,
                    };
                    let written = store.append(&session, events).map_err(store_error)?.len();
                    store.sync(&session).map_err(store_error)?;
                    let total = store.read_shared(&session).ok().map(|log| app_messages::fold(&log.events).len());
                    Ok(json!({ "session_id": session, "written": written, "total": total }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.put_messages"))?
            },
        )
        .add(
            "sessions.put_blob",
            Meta::new(Scope::Write, "Stores bytes for a session (an attachment) by content; the same bytes are stored once")
                .idempotent(true)
                .error(-32602, "invalid_params", "`base64` is not valid base64")
                .error(-32006, "too_large", "More than 64 MiB")
                .error(-32010, "session_store_unavailable", "The session's store could not be reached")
                .example(json!({ "session_id": "c1", "base64": "aGVsbG8=" }), json!({ "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", "size": 5 })),
            |_: CallCtx, _: Call, p: PutBlob| async move {
                use base64::Engine as _;
                if p.base64.len() / 4 * 3 > MAX_BLOB + 3 {
                    return Err(CepError::too_large(MAX_BLOB as u64, (p.base64.len() / 4 * 3) as u64));
                }
                let bytes = base64::engine::general_purpose::STANDARD.decode(p.base64.trim()).map_err(|e| CepError::invalid_params(format!("`base64`: {e}"), Vec::new(), None))?;
                let session = p.session_id;
                tokio::task::spawn_blocking(move || {
                    let reference = store(&session).put_blob(&session, &bytes).map_err(store_error)?;
                    Ok(json!({ "ref": reference, "size": bytes.len() }))
                })
                .await
                .map_err(|_| CepError::internal("sessions.put_blob"))?
            },
        )
        .add(
            "sessions.get_blob",
            Meta::new(Scope::Read, "Bytes stored for a session, by reference")
                .error(-32004, "blob_not_found", "No blob with this reference in the session's store")
                .example(json!({ "session_id": "c1", "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824" }), json!({ "ref": "sha256:2cf2…", "size": 5, "base64": "aGVsbG8=" })),
            |_: CallCtx, _: Call, p: GetBlob| async move {
                use base64::Engine as _;
                let session = p.session_id;
                let reference = p.reference;
                tokio::task::spawn_blocking(move || match store(&session).get_blob(&session, &reference) {
                    Ok(bytes) => Ok(json!({ "ref": reference, "size": bytes.len(), "base64": base64::engine::general_purpose::STANDARD.encode(&bytes) })),
                    Err(_) => Err(CepError::not_found("blob_not_found", format!("No blob {reference}"))),
                })
                .await
                .map_err(|_| CepError::internal("sessions.get_blob"))?
            },
        );
}
