//! `GET /health`: the liveness probe, with the chat queue and the embedding queue so a load balancer or
//! a watcher sees a busy Engine. Everything else about the system is CEP `system.*`.

use axum::response::Json;
use serde_json::{json, Value};

// ─── Health Check ────────────────────────────────────────────────────
pub async fn health_check() -> Json<Value> {
    Json(json!({
        "status": "alive",
        "engine": "Cluaiz Engine",
        "version": cluaiz_core::VERSION,
        "channel": cluaiz_core::CHANNEL,
        "message": "Cluaiz Engine is alive and operational.",
        // Chat turns waiting for the loaded model (`serving.max_queued` is the limit)
        "chat_queued": crate::handlers::chat::admission::CHAT.queued(),
        // The background embedding queue: working, idle, waiting, off or no_model
        "embedding_queue": crate::handlers::embedding_index::queue_status().state,
    }))
}
