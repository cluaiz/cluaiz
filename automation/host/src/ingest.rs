//! `call: ingest` in a step: the text of documents (PDF, DOCX, DOC, text), and with a `model` their vectors or a
//! vision model's reading, through the Engine's own ingest route (`api/src/handlers/ingest`), so extraction has one
//! owner. The route runs as the owner; a step may read less: a local file only where the automation's other steps may
//! (`engine::principal`), a URL only on a host in `permissions.network`, a model only one in `permissions.models`.

use base64::Engine as _;
use cluaiz_automation::host::RunInfo;
use cluaiz_automation::permissions;
use cluaiz_automation::{AutomationError, Kind};
use cluaiz_core::media_limits::MediaLimits;
use reqwest::{header, redirect::Policy, Url};
use std::net::SocketAddr;
use std::time::Duration;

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
async fn fetched(run: &RunInfo, source: &str, limits: &MediaLimits, timeout: Duration, read: &mut u64) -> Result<String, AutomationError> {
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
fn count(limits: &MediaLimits, read: &mut u64, more: u64) -> Result<(), AutomationError> {
    *read = read.saturating_add(more);
    limits.check_input_bytes(*read).map_err(|error| AutomationError::new(Kind::Limit, error.to_string()))
}
