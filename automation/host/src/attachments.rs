//! `attachments` of `ask` and `agent`: files, images and sounds sent with the step's message as
//! the chat's own content parts, the same parts the App's chat sends
//! (`cluaiz-app` `attachmentSerializer.ts`): `image_url`, `audio_url`, `video_url`, and `file_url`
//! for documents, each with a data URI. A PDF or another document then goes through the chat's
//! shared extraction, as a file attached in the App does.
//!
//! A source is read only where the automation may read: a path inside `permissions.folders` (or a
//! file of the run), a URL on a host in `permissions.network` (as `ingest` checks it), or a data URI.
//! A relative path starts at the project's folder, as for `call` steps (`call: ingest` too).
//! `call: embeddings`, `speech` and `transcription` read their sources with the same [`data_uri`].

use crate::engine::principal;
use crate::ingest::{count, fetched, local};
use base64::Engine as _;
use cluaiz_automation::host::RunInfo;
use cluaiz_automation::{AutomationError, Kind};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

/// The media type of a data URI: `data:<type>;base64,…`
fn data_type(uri: &str) -> String {
    uri.strip_prefix("data:").and_then(|rest| rest.split([';', ',']).next()).unwrap_or_default().to_ascii_lowercase()
}

/// The content part for one source, already a data URI
fn part(uri: String, name: &str) -> Value {
    let media_type = data_type(&uri);
    match media_type.split('/').next().unwrap_or_default() {
        "image" => json!({ "type": "image_url", "image_url": { "url": uri } }),
        "audio" => json!({ "type": "audio_url", "audio_url": { "url": uri } }),
        "video" => json!({ "type": "video_url", "video_url": { "url": uri } }),
        _ => json!({ "type": "file_url", "file_url": { "url": uri, "name": name } }),
    }
}

/// The name a document part carries: the file name of a path or URL
fn file_name(source: &str) -> String {
    if source.starts_with("data:") {
        return "attachment".into();
    }
    let path = source.split(['?', '#']).next().unwrap_or(source);
    path.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("attachment").to_string()
}

/// The folder a run's relative paths start from: its project's folder, as `call` steps use it
/// (`./files` in `permissions.folders` is the project's `files` folder)
pub(crate) fn project_root(run: &RunInfo) -> Result<PathBuf, AutomationError> {
    cluaiz_agents::workspace::project_operation(run.project_id.as_deref().unwrap_or(&run.project)).map(|found| found.root.clone()).map_err(|error| AutomationError::new(Kind::Unavailable, error))
}

/// One source as a data URI, read only where the automation may read; `read` counts the bytes
/// against the media limits
pub(crate) async fn data_uri(run: &RunInfo, source: &str, read: &mut u64) -> Result<String, AutomationError> {
    let media = cluaiz_core::Settings::current().media;
    if source.starts_with("data:") {
        count(&media.limits, read, source.len() as u64)?;
        return Ok(source.to_string());
    }
    if source.starts_with("http://") || source.starts_with("https://") {
        return fetched(run, source, &media.limits, Duration::from_millis(media.http_timeout_ms.get()), read).await;
    }
    let workspace = project_root(run)?;
    let roots = principal(run, &workspace).roots.unwrap_or_default();
    let path = local(run, &roots, &workspace, source)?;
    count(&media.limits, read, std::fs::metadata(&path).map_or(0, |file| file.len()))?;
    let bytes = std::fs::read(&path).map_err(|error| AutomationError::new(Kind::NotFound, format!("`{source}` could not be read: {error}")))?;
    let media_type = mime_guess::from_path(&path).first_raw().unwrap_or("application/octet-stream");
    Ok(format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// The content parts of `sources`, then the message's text
pub(crate) async fn content(run: &RunInfo, sources: &[String], text: &str) -> Result<Value, AutomationError> {
    let mut read = 0;
    let mut parts = Vec::with_capacity(sources.len() + 1);
    for source in sources {
        parts.push(part(data_uri(run, source, &mut read).await?, &file_name(source)));
    }
    if !text.is_empty() {
        parts.push(json!({ "type": "text", "text": text }));
    }
    Ok(Value::Array(parts))
}

/// Messages with the step's `attachments` field get their content parts; the field goes
pub(crate) async fn into_parts(run: &RunInfo, messages: &mut [Value]) -> Result<(), AutomationError> {
    for message in messages.iter_mut() {
        let Some(sources) = message.as_object_mut().and_then(|m| m.remove("attachments")) else { continue };
        let sources: Vec<String> = sources.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        if sources.is_empty() {
            continue;
        }
        let text = cluaiz_automation::refs::to_text(&message["content"]);
        message["content"] = content(run, &sources, &text).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_file_gets_the_part_the_app_sends() {
        assert_eq!(part("data:image/png;base64,AA==".into(), "a.png")["type"], "image_url");
        assert_eq!(part("data:audio/wav;base64,AA==".into(), "a.wav")["type"], "audio_url");
        assert_eq!(part("data:video/mp4;base64,AA==".into(), "a.mp4")["type"], "video_url");
        let pdf = part("data:application/pdf;base64,AA==".into(), "report.pdf");
        assert_eq!((pdf["type"].as_str(), pdf["file_url"]["name"].as_str()), (Some("file_url"), Some("report.pdf")));
        assert_eq!(file_name("C:\\Docs\\leave.docx"), "leave.docx");
        assert_eq!(file_name("https://example.com/a/b.pdf?x=1"), "b.pdf");
        assert_eq!(file_name("data:text/plain;base64,AA=="), "attachment");
    }
}
