//! `memory.*` for chat lists and pages: chat headers (title, project, the App's own fields), a page
//! of events from the end, the App's message view (`app.message` events) and chat blobs. The chat
//! lives in the stores its storage rule names (`storage.*`); these methods read and write there.

use crate::cep::CallCtx;
use cluaiz_agents::memory::{app_messages, store_for, ChatHeader, EventStore, HeaderChange, NewEvent};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// Largest blob in one call (bytes, before base64)
const MAX_BLOB: usize = 64 * 1024 * 1024;
/// Most messages in one `memory.put_messages`
const MAX_MESSAGES: usize = 100_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Chats {
    /// Only the chats of this project
    #[serde(default)]
    project_id: Option<String>,
    /// Most chats (default 500, at most 5000)
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChatId {
    /// The chat: the same value as `session_id` in chat completions
    chat_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetHeader {
    /// The chat: the same value as `session_id` in chat completions
    chat_id: String,
    /// New title; null clears it; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    title: Option<Option<String>>,
    /// The project the chat belongs to; null: no project; leave out to keep it
    #[serde(default, deserialize_with = "some")]
    #[schemars(with = "Option<String>")]
    project_id: Option<Option<String>>,
    /// The app's own fields for this chat (pinned, tags, model, …), replaced whole; null clears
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
    /// The chat: the same value as `session_id` in chat completions
    chat_id: String,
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
    /// The chat: the same value as `session_id` in chat completions
    chat_id: String,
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
    /// The chat: the same value as `session_id` in chat completions
    chat_id: String,
    /// Message objects, each with a string `id`: new ones are added, changed ones get a new version
    messages: Vec<Value>,
    /// The list is the whole chat: messages missing from it are deleted from the view
    #[serde(default)]
    replace: bool,
    /// The same value on a retry: what the first try stored is not stored again
    #[serde(default)]
    write_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PutBlob {
    /// The chat the blob belongs to (its store keeps the blob)
    chat_id: String,
    /// The bytes, base64
    base64: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetBlob {
    /// The chat the blob belongs to
    chat_id: String,
    /// `sha256:<hex>` from `memory.put_blob` or an event
    #[serde(rename = "ref")]
    reference: String,
}

fn store_error(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("chat_store_unavailable", format!("The chat store could not be used: {e}"))
}

fn store(chat: &str) -> Arc<dyn EventStore> {
    store_for(chat)
}

fn header_json(header: &ChatHeader) -> Value {
    serde_json::to_value(header).unwrap_or(Value::Null)
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "memory.chats",
            Meta::new(Scope::Read, "Stored chats (their headers), most recently updated first").example(
                json!({ "project_id": "office-report" }),
                json!({ "chats": [{ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 }] }),
            ),
            |_: CallCtx, _: Call, p: Chats| async move {
                let limit = p.limit.unwrap_or(500).min(5000);
                let chats = tokio::task::spawn_blocking(move || cluaiz_agents::memory::all_chats(p.project_id.as_deref()))
                    .await
                    .map_err(|_| CepError::internal("memory.chats"))?;
                let total = chats.len();
                let chats: Vec<Value> = chats.iter().take(limit).map(header_json).collect();
                Ok(json!({ "chats": chats, "total": total }))
            },
        )
        .add(
            "memory.header",
            Meta::new(Scope::Read, "A chat's header: title, project, times, last seq and the app's own fields")
                .error(-32004, "chat_not_found", "The chat has no header and no events")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(json!({ "chat_id": "c1" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": null, "created": "2026-12-03T10:00:00.000Z", "updated": "2026-12-03T10:05:00.000Z", "last_seq": 12 })),
            |_: CallCtx, _: Call, p: ChatId| async move {
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&chat);
                    match store.header(&chat).map_err(store_error)? {
                        Some(header) => Ok(header_json(&header)),
                        None => {
                            let last = store.last_seq(&chat).map_err(store_error)?;
                            if last == 0 {
                                return Err(CepError::not_found("chat_not_found", format!("No chat '{chat}'")));
                            }
                            Ok(json!({ "id": chat, "last_seq": last }))
                        }
                    }
                })
                .await
                .map_err(|_| CepError::internal("memory.header"))?
            },
        )
        .add(
            "memory.set_header",
            Meta::new(Scope::Write, "Creates or changes a chat's header (title, project, the app's own fields)")
                .idempotent(true)
                .error(-32602, "invalid_params", "`project_id` or the title is empty or too long")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(json!({ "chat_id": "c1", "title": "Quarterly report", "project_id": "office-report" }), json!({ "id": "c1", "title": "Quarterly report", "project_id": "office-report", "last_seq": 12 })),
            |_: CallCtx, _: Call, p: SetHeader| async move {
                if let Some(Some(project)) = &p.project_id {
                    if project.is_empty() || project.len() > 128 {
                        return Err(CepError::invalid_params("`project_id` is 1 to 128 characters", Vec::new(), None));
                    }
                }
                if p.title.as_ref().and_then(|t| t.as_ref()).is_some_and(|t| t.len() > 500) {
                    return Err(CepError::invalid_params("A title is at most 500 characters", Vec::new(), None));
                }
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    // The project decides the chat's storage rule from now on
                    if let Some(project) = &p.project_id {
                        cluaiz_agents::memory::backends::config::set_route(&chat, project.as_deref()).map_err(store_error)?;
                    }
                    let header = store(&chat).set_header(&chat, HeaderChange { title: p.title, project_id: p.project_id, app: p.app }).map_err(store_error)?;
                    Ok(header_json(&header))
                })
                .await
                .map_err(|_| CepError::internal("memory.set_header"))?
            },
        )
        .add(
            "memory.page",
            Meta::new(Scope::Read, "A page of a chat's events from the end, oldest first within the page")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(
                    json!({ "chat_id": "c1", "limit": 2 }),
                    json!({ "chat_id": "c1", "more": true, "events": [{ "seq": 11, "kind": "message", "role": "user", "text": "Hi" }, { "seq": 12, "kind": "message", "role": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, _: Call, p: PageParams| async move {
                let limit = p.limit.unwrap_or(100).clamp(1, 5000);
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    let page = store(&chat).read_page(&chat, p.before_seq, limit).map_err(store_error)?;
                    Ok(json!({ "chat_id": chat, "more": page.more, "events": page.events }))
                })
                .await
                .map_err(|_| CepError::internal("memory.page"))?
            },
        )
        .add(
            "memory.messages",
            Meta::new(Scope::Read, "The app's messages of a chat (newest version of each), oldest first; pages count from the end")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(
                    json!({ "chat_id": "c1", "limit": 50 }),
                    json!({ "chat_id": "c1", "total": 2, "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }, { "id": "m2", "sender": "assistant", "text": "Hello" }] }),
                ),
            |_: CallCtx, _: Call, p: Messages| async move {
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    let log = store(&chat).read_shared(&chat).map_err(store_error)?;
                    let messages = app_messages::fold(&log.events);
                    let total = messages.len();
                    let end = total.saturating_sub(p.offset.unwrap_or(0));
                    let start = p.limit.map_or(0, |l| end.saturating_sub(l));
                    Ok(json!({ "chat_id": chat, "total": total, "messages": &messages[start..end] }))
                })
                .await
                .map_err(|_| CepError::internal("memory.messages"))?
            },
        )
        .add(
            "memory.put_messages",
            Meta::new(Scope::Write, "Saves the app's messages of a chat: new and changed ones become new events; nothing is rewritten")
                .idempotent(true)
                .error(-32602, "invalid_params", "A message has no string `id`, or an id is sent twice")
                .error(-32006, "too_large", "More than 100 000 messages")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(json!({ "chat_id": "c1", "messages": [{ "id": "m1", "sender": "user", "text": "Hi" }], "write_id": "w_81f2" }), json!({ "chat_id": "c1", "written": 1, "total": 1 })),
            |_: CallCtx, _: Call, p: PutMessages| async move {
                if p.messages.len() > MAX_MESSAGES {
                    return Err(CepError::too_large(MAX_MESSAGES as u64, p.messages.len() as u64));
                }
                if let Some(id) = &p.write_id {
                    if !cluaiz_agents::memory::events::valid_client_id(id) || id.len() > 100 {
                        return Err(CepError::invalid_params("`write_id` is 1 to 100 visible characters without spaces", Vec::new(), None));
                    }
                }
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    let store = store(&chat);
                    // A remote primary that is down cannot be read: the messages are queued whole
                    // (the outbox), deletions wait for the next save that can read the chat
                    let (current, replace) = match store.read_shared(&chat) {
                        Ok(log) => (app_messages::fold(&log.events), p.replace),
                        Err(e) => {
                            tracing::warn!("⚠️ [Memory] Chat {} not readable now ({:#}); saving the messages as sent", chat, e);
                            (Vec::new(), false)
                        }
                    };
                    let changes = app_messages::changes(&current, &p.messages, replace).map_err(|e| CepError::invalid_params(e, Vec::new(), None))?;
                    let events: Vec<NewEvent> = match &p.write_id {
                        Some(write) => changes.into_iter().enumerate().map(|(i, e)| e.with_id(format!("{write}:{i}"))).collect(),
                        None => changes,
                    };
                    let written = store.append(&chat, events).map_err(store_error)?.len();
                    store.sync(&chat).map_err(store_error)?;
                    let total = store.read_shared(&chat).ok().map(|log| app_messages::fold(&log.events).len());
                    Ok(json!({ "chat_id": chat, "written": written, "total": total }))
                })
                .await
                .map_err(|_| CepError::internal("memory.put_messages"))?
            },
        )
        .add(
            "memory.put_blob",
            Meta::new(Scope::Write, "Stores bytes for a chat (an attachment) by content; the same bytes are stored once")
                .idempotent(true)
                .error(-32602, "invalid_params", "`base64` is not valid base64")
                .error(-32006, "too_large", "More than 64 MiB")
                .error(-32010, "chat_store_unavailable", "The chat's store could not be reached")
                .example(json!({ "chat_id": "c1", "base64": "aGVsbG8=" }), json!({ "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", "size": 5 })),
            |_: CallCtx, _: Call, p: PutBlob| async move {
                use base64::Engine as _;
                if p.base64.len() / 4 * 3 > MAX_BLOB + 3 {
                    return Err(CepError::too_large(MAX_BLOB as u64, (p.base64.len() / 4 * 3) as u64));
                }
                let bytes = base64::engine::general_purpose::STANDARD.decode(p.base64.trim()).map_err(|e| CepError::invalid_params(format!("`base64`: {e}"), Vec::new(), None))?;
                let chat = p.chat_id;
                tokio::task::spawn_blocking(move || {
                    let reference = store(&chat).put_blob(&chat, &bytes).map_err(store_error)?;
                    Ok(json!({ "ref": reference, "size": bytes.len() }))
                })
                .await
                .map_err(|_| CepError::internal("memory.put_blob"))?
            },
        )
        .add(
            "memory.get_blob",
            Meta::new(Scope::Read, "Bytes stored for a chat, by reference")
                .error(-32004, "blob_not_found", "No blob with this reference in the chat's store")
                .example(json!({ "chat_id": "c1", "ref": "sha256:2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824" }), json!({ "ref": "sha256:2cf2…", "size": 5, "base64": "aGVsbG8=" })),
            |_: CallCtx, _: Call, p: GetBlob| async move {
                use base64::Engine as _;
                let chat = p.chat_id;
                let reference = p.reference;
                tokio::task::spawn_blocking(move || match store(&chat).get_blob(&chat, &reference) {
                    Ok(bytes) => Ok(json!({ "ref": reference, "size": bytes.len(), "base64": base64::engine::general_purpose::STANDARD.encode(&bytes) })),
                    Err(_) => Err(CepError::not_found("blob_not_found", format!("No blob {reference}"))),
                })
                .await
                .map_err(|_| CepError::internal("memory.get_blob"))?
            },
        );
}
