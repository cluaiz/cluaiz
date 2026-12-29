use serde::Deserialize;
pub mod slots;

/// Shared filesystem authorization for every attachment consumer. Remote/inline data
/// has no client-selected local file; temporary source lifetime belongs to cluaiz-media.
/// `owner`: the source was sent by the owner, or by the Engine itself. For any other caller an attachment is a
/// file it reads, so the owner's folders are closed as in `fs.read`. CEP methods check their own `Call`.
pub(crate) async fn authorize_source(
    state: &std::sync::Arc<crate::AppState>,
    source: &mut String,
    owner: bool,
) -> Result<Option<std::path::PathBuf>, (&'static str, String)> {
    let Some(path) = cluaiz_media::source::local_source_path(source)
        .map_err(|error| ("invalid_request_error", error.to_string()))?
    else {
        return Ok(None);
    };
    let workspace = state.current_workspace_dir.read().await.clone();
    let path = path
        .to_str()
        .ok_or_else(|| ("invalid_request_error", "Media path must be UTF-8".into()))?;
    let canonical = crate::cep::roots::resolve(path, &workspace, false)
        .map_err(|error| ("invalid_request_error", error.to_string()))?;
    // The text of an attachment goes into a prompt or into the answer, so keys are never read as one
    let closed = crate::cep::roots::closed();
    if closed.seals(&canonical) {
        return Err(("permission_error", "The folder of the artifacts is only for the Engine: read the item with `artifacts.get`".into()));
    }
    if closed.secret.iter().any(|secret| cluaiz_cep::closed::holds(secret, &canonical)) {
        return Err(("permission_error", "The session token, the Engine's settings and its backups cannot be attached".into()));
    }
    if !owner && closed.hides(&canonical, &[]) {
        return Err(("permission_error", "Only the owner attaches files of the Cluaiz home outside the workspace; send the file itself as a data URI".into()));
    }
    *source = canonical
        .to_str()
        .ok_or_else(|| ("invalid_request_error", "Media path must be UTF-8".into()))?
        .to_owned();
    Ok(Some(canonical))
}

/// Actual shared request policy/preparation owner; consumers import it directly.
pub(crate) async fn prepare_authorized_media(
    state: &std::sync::Arc<crate::AppState>,
    owner: bool,
    mut request: cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::InputPart>>,
    settings: &cluaiz_core::ActiveUserSettings,
    document_images: bool,
    cancellation: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    progress: Option<cluaiz_core::processing::ProcessingReporter>,
) -> Result<cluaiz_core::ChatEnvelope<Vec<cluaiz_core::media::PreparedPart>>, (&'static str, String)>
{
    use cluaiz_core::media::InputPart;
    let mut allowed = std::collections::HashSet::new();
    for part in request
        .messages
        .iter_mut()
        .flat_map(|message| &mut message.content)
    {
        let source = match part {
            InputPart::Image { source }
            | InputPart::Audio { source }
            | InputPart::Document { source }
            | InputPart::Video { source, .. } => source,
            _ => continue,
        };
        if let Some(canonical) = authorize_source(state, source, owner).await? {
            allowed.insert(canonical);
        }
    }
    let mut resolver = cluaiz_media::source::SourceResolver::from_environment(settings.media)
        .map_err(|error| ("invalid_request_error", error.to_string()))?
        .with_document_images(document_images);
    if let Some(signal) = cancellation {
        resolver = resolver.with_cancellation(signal);
    }
    resolver = resolver.with_progress(progress);
    cluaiz_media::request::prepare_chat(request, &resolver, |path| {
        if allowed.contains(path) {
            Ok(())
        } else {
            anyhow::bail!("Media file was not authorized for this request")
        }
    })
    .await
    .map_err(|error| ("invalid_request_error", format!("{error:#}")))
}

/// Prepare one authorized audio source for STT or a speech speaker reference.
pub(crate) async fn prepare_authorized_audio(
    state: &std::sync::Arc<crate::AppState>,
    owner: bool,
    source: String,
    settings: &cluaiz_core::ActiveUserSettings,
    cancellation: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<cluaiz_core::media::DecodedAudio, (&'static str, String)> {
    use cluaiz_core::{
        media::{InputPart, PreparedPart},
        ChatEnvelope, ChatMessage,
    };
    let request = ChatEnvelope {
        messages: vec![ChatMessage {
            role: "user".into(),
            content: vec![InputPart::Audio { source }],
        }],
        samplers: Default::default(),
        think_mode: "off".into(),
        reasoning_effort: Default::default(),
        reasoning_budget_message: None,
        chat_template_kwargs: None,
        grammar: None,
        response_format: None,
        tools: None,
        tool_choice: None,
        parallel_tool_calls: false,
        stop: Vec::new(),
        logit_bias: Vec::new(),
    };
    let prepared =
        prepare_authorized_media(state, owner, request, settings, false, cancellation, None)
            .await?;
    match prepared.messages.into_iter().flat_map(|m| m.content).next() {
        Some(PreparedPart::Audio { audio }) => Ok(audio),
        _ => Err(("invalid_input", "Audio source did not produce PCM".into())),
    }
}

/// CEP shares the standard canonicalizer, then checks its trusted Call before any read/fetch.
pub(crate) async fn authorize_source_for_call(
    state: &std::sync::Arc<crate::AppState>,
    call: &cluaiz_cep::Call,
    source: &mut String,
) -> Result<(), cluaiz_cep::CepError> {
    let path = authorize_source(state, source, true)
        .await
        .map_err(|(_, message)| crate::cep::roots::invalid("source", &message))?;
    if let Some(path) = path {
        call.check_path(&path)?;
    }
    Ok(())
}

/// Shared task error envelope; preserve local-file approval details for clients.
pub(crate) fn task_error(
    status: axum::http::StatusCode,
    kind: &str,
    message: impl ToString,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    use serde_json::{json, Value};
    let message = message.to_string();
    let details = if kind == "permission_error" {
        serde_json::from_str::<Value>(&message).ok()
    } else {
        None
    };
    (status, axum::Json(json!({"status":"error", "error":{"type":kind,
        "message":details.as_ref().and_then(|d|d.get("message")).and_then(Value::as_str).unwrap_or(&message),
        "details":details}}))).into_response()
}

/// `keep_alive` as minutes. A number is minutes (`-1` = until replaced, `0` = unload now), as before.
/// A string may also carry Ollama's units: `"30s"`, `"5m"`, `"1h"` (seconds round up to whole
/// minutes), or be a plain number such as `"-1"`.
pub fn keep_alive_minutes<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => n
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .map(Some)
            .ok_or_else(|| D::Error::custom("keep_alive must be a whole number of minutes")),
        Some(serde_json::Value::String(text)) => parse_keep_alive(&text)
            .map(Some)
            .ok_or_else(|| D::Error::custom(format!("keep_alive {text:?}: use minutes (5), or a duration such as \"30s\", \"5m\", \"1h\""))),
        Some(_) => Err(D::Error::custom("keep_alive must be a number of minutes or a duration string")),
    }
}

fn parse_keep_alive(text: &str) -> Option<i32> {
    let text = text.trim();
    if let Ok(minutes) = text.parse::<i32>() {
        return Some(minutes);
    }
    let (number, unit) = text.split_at(text.find(|c: char| c.is_ascii_alphabetic())?);
    let number: f64 = number.trim().parse().ok()?;
    if number < 0.0 {
        return Some(-1);
    }
    let seconds = match unit.trim() {
        "s" => number,
        "m" => number * 60.0,
        "h" => number * 3600.0,
        _ => return None,
    };
    i32::try_from((seconds / 60.0).ceil() as i64).ok()
}

#[cfg(test)]
mod tests {
    use super::authorize_source;
    use std::sync::Arc;

    #[tokio::test]
    async fn test_standard_local_source_uses_owner_and_shared_canonical_path() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("owner.md");
        std::fs::write(&file, "owner attachment").unwrap();
        let state = Arc::new(crate::AppState::new_test_state(workspace.path().to_owned()));
        state.permission_schema.write().await.agent_security_mode = "strict".into();
        let mut source = file.to_string_lossy().to_string();
        let canonical = authorize_source(&state, &mut source, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(canonical, std::fs::canonicalize(file).unwrap());
        assert_eq!(source, canonical.to_str().unwrap());
    }

    #[tokio::test]
    async fn test_standard_relative_missing_and_inline_sources_share_one_boundary() {
        let workspace = tempfile::tempdir().unwrap();
        std::fs::write(workspace.path().join("notes.md"), "notes").unwrap();
        let state = Arc::new(crate::AppState::new_test_state(workspace.path().to_owned()));
        let mut relative = "notes.md".to_owned();
        let resolved = authorize_source(&state, &mut relative, false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved,
            std::fs::canonicalize(workspace.path().join("notes.md")).unwrap()
        );
        let mut missing = "missing.md".to_owned();
        assert_eq!(
            authorize_source(&state, &mut missing, true)
                .await
                .unwrap_err()
                .0,
            "invalid_request_error"
        );
        let mut inline = "data:text/plain;base64,bm90ZXM=".to_owned();
        let before = inline.clone();
        assert!(authorize_source(&state, &mut inline, false)
            .await
            .unwrap()
            .is_none());
        assert_eq!(inline, before);
    }

    #[test]
    fn keep_alive_takes_minutes_or_ollama_durations() {
        assert_eq!(super::parse_keep_alive("5"), Some(5));
        assert_eq!(super::parse_keep_alive("-1"), Some(-1));
        assert_eq!(super::parse_keep_alive("5m"), Some(5));
        assert_eq!(super::parse_keep_alive("30s"), Some(1));
        assert_eq!(super::parse_keep_alive("0s"), Some(0));
        assert_eq!(super::parse_keep_alive("1h"), Some(60));
        assert_eq!(super::parse_keep_alive("-1m"), Some(-1));
        assert_eq!(super::parse_keep_alive("5d"), None);
        assert_eq!(super::parse_keep_alive("soon"), None);
    }
}
