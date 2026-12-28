//! `call: embeddings`, `call: speech` and `call: transcription`: the Engine's own routes
//! (`POST /v1/embeddings`, `/v1/audio/speech`, `/v1/audio/transcriptions`) in the same program, so
//! installed models and providers' models answer as they do for any caller. As for `ingest`
//! (`ingest.rs`), the route runs as the owner and a step may use less: its model only one in
//! `permissions.models` (no model: the default model, which needs `*`), an audio file or image only
//! from a path inside `permissions.folders` (or a file of the run), a URL on a host in
//! `permissions.network`, or a data URI. A local source is read here and sent as a data URI, so the
//! route never opens a path the automation may not read.

use crate::attachments::data_uri;
use axum::extract::State;
use axum::Json;
use cluaiz_api::AppState;
use cluaiz_automation::host::RunInfo;
use cluaiz_automation::permissions;
use cluaiz_automation::{AutomationError, Kind};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The longest answer read back from a route (speech is a WAV data URI)
const MAX_BODY_BYTES: usize = 256 << 20;

fn denied(message: String) -> AutomationError {
    AutomationError::new(Kind::Permission, message)
}

/// Runs one of the routes for a step and gives its JSON answer
pub async fn run(state: &Arc<AppState>, run: &RunInfo, route: &str, mut params: Map<String, Value>) -> Result<Value, AutomationError> {
    if !permissions::allows_scope(&run.permissions, "read") {
        return Err(denied(format!("`{route}` needs the scope `read` in the automation's permissions.scopes")));
    }
    let model = params.get("model").and_then(Value::as_str).filter(|m| !m.trim().is_empty() && *m != "auto");
    if !permissions::allows_model(&run.permissions, model) {
        return Err(denied(format!("the model `{}` is not in the automation's permissions.models", model.unwrap_or("default (needs *)"))));
    }
    // A step takes one answer, not a stream of events
    if route != "embeddings" {
        params.insert("stream".into(), Value::Bool(false));
    }
    let mut read = 0;
    let response = match route {
        "embeddings" => {
            // One image with optional text: the image is read here
            if let Some(parts) = params.get_mut("input").and_then(Value::as_array_mut) {
                for part in parts.iter_mut() {
                    if let Some(source) = part.get("source").and_then(Value::as_str).map(String::from) {
                        part["source"] = Value::String(data_uri(run, &source, &mut read).await?);
                    }
                }
            }
            let body = serde_json::to_vec(&params).unwrap_or_default();
            cluaiz_api::handlers::embeddings::embeddings_entry(State(state.clone()), None, body.into()).await
        }
        "speech" => cluaiz_api::handlers::audio::speech(State(state.clone()), None, Json(Value::Object(params))).await,
        "transcription" => {
            if let Some(file) = params.get("file").and_then(Value::as_str).map(String::from) {
                params.insert("file".into(), Value::String(data_uri(run, &file, &mut read).await?));
            }
            if let Some(source) = params.get_mut("input_source").and_then(Value::as_object_mut) {
                let kind = source.get("type").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
                if matches!(kind.as_str(), "url" | "file" | "audio") {
                    let data = source.get("data").and_then(Value::as_str).unwrap_or_default().to_string();
                    source.insert("data".into(), Value::String(data_uri(run, &data, &mut read).await?));
                    source.insert("type".into(), Value::String("base64".into()));
                }
            }
            cluaiz_api::handlers::audio::transcriptions(State(state.clone()), None, Json(Value::Object(params))).await
        }
        other => return Err(AutomationError::new(Kind::NotFound, format!("`{other}` is not an Engine route"))),
    };
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), MAX_BODY_BYTES).await.map_err(|error| AutomationError::new(Kind::Unavailable, format!("{route} answer: {error}")))?;
    let answer: Value = serde_json::from_slice(&body).map_err(|error| AutomationError::new(Kind::Unavailable, format!("{route} answer: {error}")))?;
    if status.is_success() {
        return Ok(answer);
    }
    let message = answer.pointer("/error/message").and_then(Value::as_str).unwrap_or("the route failed").to_string();
    let kind = match status.as_u16() {
        403 => Kind::Permission,
        404 => Kind::NotFound,
        413 => Kind::Limit,
        429 => Kind::RateLimit,
        400 | 422 => Kind::InvalidInput,
        _ => Kind::Unavailable,
    };
    Err(AutomationError::new(kind, message).with_details(answer))
}
