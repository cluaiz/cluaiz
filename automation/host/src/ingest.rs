//! `call: ingest` in a step: the text of documents (PDF, DOCX, DOC, text), and with a `model` their vectors or a
//! vision model's reading, through the Engine's own ingest route (`api/src/handlers/ingest`), so extraction has one
//! owner. The route runs as the owner; a step may read less: a local file only where the automation's other steps may
//! (`engine::principal`), a URL only on a host in `permissions.network`, a model only one in `permissions.models`.

use crate::engine::{expand_home, principal, step_error};
use axum::extract::State;
use axum::Json;
use base64::Engine as _;
use cluaiz_api::handlers::ingest::{file_ingest, IngestPayload};
use cluaiz_api::AppState;
use cluaiz_automation::host::RunInfo;
use cluaiz_automation::permissions;
use cluaiz_automation::{AutomationError, Kind};
use cluaiz_core::media_limits::MediaLimits;
use reqwest::{header, redirect::Policy, Url};
use serde_json::{Map, Value};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The longest answer read back from the route (its own output limit is the media decoded-byte limit)
const MAX_BODY_BYTES: usize = 256 << 20;
/// Redirects followed for a URL, as for `http_fetch`
const MAX_REDIRECTS: usize = 5;

fn denied(message: String) -> AutomationError {
    AutomationError::new(Kind::Permission, message)
}

fn invalid(message: String) -> AutomationError {
    AutomationError::new(Kind::InvalidInput, message)
}

fn network(message: String) -> AutomationError {
    AutomationError::new(Kind::Network, message)
}

/// Where one hop of a download connects to. A host only a pattern matches (`*.example.com`) must be on the public
/// internet, as for `http_fetch`; a host written out in `permissions.network` may be the user's own server. The
/// download goes to the addresses checked here, so a second lookup cannot give others.
async fn addresses(run: &RunInfo, url: &Url) -> Result<Vec<SocketAddr>, AutomationError> {
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return Err(invalid(format!("`{url}` has no host")));
    };
    if !matches!(url.scheme(), "http" | "https") || !permissions::allows_host(&run.permissions, host) {
        return Err(denied(format!("`{host}` is not in the automation's permissions.network")));
    }
    let found: Vec<SocketAddr> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port)).await.map_err(|error| network(format!("could not find `{host}`: {error}")))?.collect();
    if !permissions::names_host(&run.permissions, host) && !found.iter().all(|address| cluaiz_agents::plugins::net::is_public(address.ip())) {
        return Err(denied(format!("`{host}` is a local or private address; to read from it, write this host itself in permissions.network")));
    }
    Ok(found)
}

/// The document at a URL as a data URI. The ingest route would follow a redirect to any host; here every hop is
/// checked as the first one is. `read` counts the bytes of all of the step's documents.
pub(crate) async fn fetched(run: &RunInfo, source: &str, limits: &MediaLimits, timeout: Duration, read: &mut u64) -> Result<String, AutomationError> {
    let mut url = Url::parse(source).map_err(|error| invalid(format!("`{source}` is not a URL ingest can read: {error}")))?;
    let failed = |error: reqwest::Error| network(error.without_url().to_string());
    for _ in 0..=MAX_REDIRECTS {
        let found = addresses(run, &url).await?;
        let client = reqwest::Client::builder().no_proxy().timeout(timeout).redirect(Policy::none())
            .resolve_to_addrs(url.host_str().unwrap_or_default(), &found).build().map_err(failed)?;
        let mut answer = client.get(url.clone()).send().await.map_err(failed)?;
        let status = answer.status();
        if let Some(next) = answer.headers().get(header::LOCATION).filter(|_| status.is_redirection()) {
            url = next.to_str().ok().and_then(|next| url.join(next).ok()).ok_or_else(|| network(format!("`{source}` redirects to an address that is not a URL")))?;
            continue;
        }
        if !status.is_success() {
            let kind = match status.as_u16() { 404 | 410 => Kind::NotFound, 429 => Kind::RateLimit, _ => Kind::Network };
            return Err(AutomationError::new(kind, format!("`{source}` answered {status}")));
        }
        // Only a plain `type/subtype` fits in a data URI
        let media_type = answer.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).and_then(|v| v.split([';', ',']).next())
            .map(str::trim).filter(|v| v.chars().all(|c| c.is_ascii_alphanumeric() || "/+-._".contains(c))).unwrap_or_default().to_string();
        let mut bytes = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(failed)? {
            count(limits, read, part.len() as u64)?;
            bytes.extend_from_slice(&part);
        }
        return Ok(format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)));
    }
    Err(network(format!("`{source}` redirects more than {MAX_REDIRECTS} times")))
}

/// Adds to the bytes read so far; all of a step's documents together stay under the route's input limit
pub(crate) fn count(limits: &MediaLimits, read: &mut u64, more: u64) -> Result<(), AutomationError> {
    *read = read.saturating_add(more);
    limits.check_input_bytes(*read).map_err(|error| AutomationError::new(Kind::Limit, error.to_string()))
}

/// The full path of a local document, when the automation may read it
pub(crate) fn local(run: &RunInfo, roots: &[PathBuf], workspace: &Path, source: &str) -> Result<String, AutomationError> {
    if source.contains("://") || source.starts_with("file:") {
        return Err(invalid("a document source is a path, an http(s) URL or a data URI".into()));
    }
    let outside = || denied(format!("`{source}` is outside the automation's permissions.folders"));
    // Looking at `\\host\share` already connects to that host, so it must be in a granted folder as written
    if source.replace('\\', "/").starts_with("//") && !permissions::allows_folder(&run.permissions, source) && !roots.iter().any(|root| Path::new(source).starts_with(root)) {
        return Err(outside());
    }
    let path = cluaiz_api::cep::roots::resolve(&expand_home(source).to_string_lossy(), workspace, false).map_err(step_error)?;
    if !roots.iter().any(|root| path.starts_with(root)) || cluaiz_api::cep::roots::closed().hides(&path, roots) {
        return Err(outside());
    }
    path.to_str().map(String::from).ok_or_else(|| invalid("the path is not UTF-8".into()))
}

/// Runs the ingest route for a step and gives its answer: `{ status, total_sources, processed_sources }`, each
/// source with its `parts` (each page's `text`) and `chunks`. Every source failing is the step's error; some failing is `partial`.
pub async fn run(state: &Arc<AppState>, run: &RunInfo, mut params: Map<String, Value>) -> Result<Value, AutomationError> {
    let workspace = crate::attachments::project_root(run)?;
    if !permissions::allows_scope(&run.permissions, "read") {
        return Err(denied("`ingest` needs the scope `read` in the automation's permissions.scopes".into()));
    }
    let roots = principal(run, &workspace).roots.unwrap_or_default();
    let asked: Vec<String> = match params.get("source") {
        Some(Value::String(source)) => vec![source.clone()],
        Some(Value::Array(list)) => list.iter().map(|item| item.as_str().map(String::from).ok_or_else(|| invalid(format!("a document source is text, not {item}")))).collect::<Result<_, _>>()?,
        _ => return Err(invalid("ingest needs `source`: a path, a URL or a data URI, or a list of them".into())),
    };
    if let Some(model) = params.get("model").and_then(Value::as_str) {
        if !permissions::allows_model(&run.permissions, Some(model)) {
            return Err(denied(format!("`{model}` is not in the automation's permissions.models")));
        }
    }
    let mut sources = Vec::with_capacity(asked.len());
    let media = cluaiz_core::Settings::current().media;
    let (timeout, mut read) = (Duration::from_millis(media.http_timeout_ms.get()), 0);
    for source in &asked {
        sources.push(if source.starts_with("data:") {
            source.clone()
        } else if source.starts_with("http://") || source.starts_with("https://") {
            fetched(run, source, &media.limits, timeout, &mut read).await?
        } else {
            let path = local(run, &roots, &workspace, source)?;
            count(&media.limits, &mut read, std::fs::metadata(&path).map_or(0, |file| file.len()))?;
            path
        });
    }
    params.insert("source".into(), Value::from(sources));
    let payload: IngestPayload = serde_json::from_value(Value::Object(params)).map_err(|error| invalid(format!("ingest: {error}")))?;
    let response = file_ingest(State(state.clone()), None, Json(payload)).await;
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), MAX_BODY_BYTES).await.map_err(|error| AutomationError::new(Kind::Unavailable, format!("ingest answer: {error}")))?;
    let mut answer: Value = serde_json::from_slice(&body).map_err(|error| AutomationError::new(Kind::Unavailable, format!("ingest answer: {error}")))?;
    // The route names each source as it was given here (a full path, a data URI); the step gets back its own text
    for (item, source) in answer.get_mut("processed_sources").and_then(Value::as_array_mut).into_iter().flatten().zip(&asked) {
        if !source.starts_with("data:") {
            item["source"] = Value::from(source.as_str());
        }
    }
    if status.is_success() {
        return Ok(answer);
    }
    let message = answer.pointer("/error/message").and_then(Value::as_str)
        .or_else(|| answer.pointer("/processed_sources/0/error").and_then(Value::as_str))
        .unwrap_or("ingest failed").to_string();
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
