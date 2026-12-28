//! `kv.*`: the saved KV cache per session. Its settings are `config` section `kv` (`kv` in
//! settings.json). Any client that sends a `session_id` with its chat requests gets the same saved KV.

use super::sessions::gate_known;
use crate::cep::CallCtx;
use cluaiz_cep::{Call, Meta, NoParams, Registry, Scope};
use cluaiz_runtime::session_kv;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SessionId {
    /// The session: the `session_id` its chat requests send
    session_id: String,
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "kv.status",
            Meta::new(Scope::Read, "Where saved KV caches are kept, the disk they use, and the caller's sessions that have one (most recently used first)")
                .example(json!({}), json!({ "directory": "C:/Users/me/.cluaiz/memory/sessions", "bytes": 28774640,
                    "sessions": [{ "session_id": "c1", "bytes": 28774640, "tokens": 743, "positions": 743,
                        "model": "C:/Users/me/.cluaiz/models/chat/gemma-4-e4b/gemma-4-E4B-it-Q4_K_M.gguf",
                        "key": "C:/Users/me/.cluaiz/models/chat/gemma-4-e4b/gemma-4-E4B-it-Q4_K_M.gguf|ctx=Auto|ngl=None",
                        "saved_at": 1792951094, "last_used": 1792951094 }] })),
            |_: CallCtx, call: Call, _: NoParams| async move {
                let mut usage = session_kv::usage();
                let mut sessions = Vec::with_capacity(usage.sessions.len());
                for session in std::mem::take(&mut usage.sessions) {
                    if gate_known(&call, &session.session_id).await.is_ok() {
                        sessions.push(session);
                    }
                }
                Ok(json!({ "directory": session_kv::directory(), "bytes": usage.bytes, "sessions": sessions }))
            },
        )
        .add(
            "kv.delete",
            Meta::new(Scope::Write, "Forgets one session's saved KV").destructive().example(json!({ "session_id": "c1" }), json!({ "session_id": "c1", "deleted": true })),
            |_: CallCtx, call: Call, p: SessionId| async move {
                gate_known(&call, &p.session_id).await?;
                Ok(json!({ "session_id": p.session_id, "deleted": session_kv::delete(&p.session_id) }))
            },
        )
        .add(
            "kv.clear",
            Meta::new(Scope::Write, "Forgets every session's saved KV").destructive().example(json!({}), json!({ "deleted": 3 })),
            |_: CallCtx, _: Call, _: NoParams| async move { Ok(json!({ "deleted": session_kv::clear() })) },
        );
}
