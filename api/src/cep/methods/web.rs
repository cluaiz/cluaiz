//! `web.*`: websites and external APIs for a project's sources, read by the Engine itself
//! (`cluaiz_agents::web`). No plugin has to be installed.

use crate::cep::{roots, CallCtx};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CrawlParams {
    /// Where to start, e.g. `https://example.com/help`; a bare domain gets https
    url: String,
    /// How many links away from the start a page may be, 0 to 10 (default 1)
    #[serde(skip_serializing_if = "Option::is_none")]
    depth: Option<u64>,
    /// Most pages of this call, 1 to 15 (default 4)
    #[serde(skip_serializing_if = "Option::is_none")]
    max_pages: Option<u64>,
    /// Characters of text per page, 1 to 3000 (default 1000)
    #[serde(skip_serializing_if = "Option::is_none")]
    max_chars: Option<u64>,
    /// 1 to 32 path prefixes that found pages must have, e.g. `/help`; the start is always read
    #[serde(skip_serializing_if = "Option::is_none")]
    include_paths: Option<Vec<String>>,
    /// 1 to 32 path prefixes that are left out, also when `include_paths` has them
    #[serde(skip_serializing_if = "Option::is_none")]
    exclude_paths: Option<Vec<String>>,
    /// The website's XML sitemap, on the same host as the start; needs a depth of 1 or more
    #[serde(skip_serializing_if = "Option::is_none")]
    sitemap_url: Option<String>,
    /// 1 to 8 further https origins to follow, e.g. `https://docs.example.com`
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed_origins: Option<Vec<String>>,
    /// The `continuation` of the last answer, to go on: with that answer's `url` and the same options
    #[serde(skip_serializing_if = "Option::is_none")]
    continuation: Option<Value>,
    /// The project folder the pages are for (default: the workspace)
    #[serde(skip_serializing)]
    path: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadParams {
    /// The page's address
    url: String,
    /// `markdown` (default) or `text`
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    /// Most characters of `content`, 1 to 200000 (default 50000)
    #[serde(skip_serializing_if = "Option::is_none")]
    max_chars: Option<u64>,
    /// `{}` for the first copy, then the `refresh` of the last answer with its `url` and the same options:
    /// a page that did not change is answered with `not_modified`, and one longer than `max_chars` is an error
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh: Option<Value>,
    /// The project folder the page is for (default: the workspace)
    #[serde(skip_serializing)]
    path: Option<String>,
}

/// The project folder of a call, for a caller who may work on its sources
async fn project(ctx: &CallCtx, call: &Call, path: Option<&str>) -> Result<PathBuf, CepError> {
    let workspace = ctx.state.current_workspace_dir.read().await.clone();
    let dir = roots::resolve(path.unwrap_or("."), &workspace, false)?;
    call.check_path(&dir)?;
    if !dir.is_dir() {
        return Err(roots::invalid("path", "The project folder must be a directory"));
    }
    let user = call.principal.user().unwrap_or_else(|| cluaiz_agents::memory::directory::LOCAL_USER.to_string());
    if !cluaiz_agents::workspace::sources::may_add(&user, &dir) {
        return Err(CepError::forbidden("project"));
    }
    Ok(dir)
}

/// Runs a reader of `cluaiz_agents::web` with `params` as its input
async fn reading(params: impl Serialize, reader: fn(&Value) -> Result<Value, String>) -> Result<Value, CepError> {
    let failed = |error: String| CepError::unavailable("web_unavailable", error);
    let input = serde_json::to_value(params).map_err(|error| failed(error.to_string()))?;
    tokio::task::spawn_blocking(move || reader(&input)).await.map_err(|error| failed(error.to_string()))?.map_err(|wrong| roots::invalid("params", &wrong))
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "web.crawl",
            Meta::new(Scope::Exec, "Find the pages of a website, a bounded number per call, with title, text and signals; no plugin is needed")
                .error(-32602, "invalid_params", "A wrong address, limit, path prefix or `continuation`; nothing was requested")
                .error(-32002, "forbidden", "The caller is no member of the project, or its folder is outside the caller's roots")
                .example(
                    json!({ "url": "example.com", "max_pages": 2, "max_chars": 80 }),
                    json!({
                        "status": "success", "url": "https://example.com/", "requests": 2, "sitemap_requests": 0, "sitemap_truncated": false,
                        "pages": [{ "status": "success", "url": "https://example.com/", "title": "Example Domain", "content": "This domain is for use in documentation examples without needing permission.", "content_truncated": true, "links_truncated": false, "source_truncated": false, "depth": 0, "parent": null, "noindex": false, "sign_in": false }],
                        "failed": 0, "blocked": 0, "pending": 0, "continuation": null
                    }),
                ),
            |ctx: CallCtx, call: Call, p: CrawlParams| async move {
                project(&ctx, &call, p.path.as_deref()).await?;
                reading(p, cluaiz_agents::web::crawl).await
            },
        )
        .add(
            "web.read",
            Meta::new(Scope::Exec, "Read one web page as Markdown or text to keep a copy, or learn that it did not change; no plugin is needed")
                .error(-32602, "invalid_params", "A wrong address, format, limit or `refresh`; nothing was requested")
                .error(-32002, "forbidden", "The caller is no member of the project, or its folder is outside the caller's roots")
                .example(
                    json!({ "url": "https://example.com/refund", "refresh": {} }),
                    json!({
                        "status": "success", "http_status": 200, "url": "https://example.com/refund", "title": "Refunds", "description": "How long a refund takes", "format": "markdown", "content": "# Refunds\n\n30 days.", "truncated": false, "noindex": false, "sign_in": false,
                        "refresh": { "url": "https://example.com/refund", "view": ["markdown", 50000], "etag": "\"v1\"" }
                    }),
                ),
            |ctx: CallCtx, call: Call, p: ReadParams| async move {
                project(&ctx, &call, p.path.as_deref()).await?;
                reading(p, cluaiz_agents::web::read).await
            },
        );
}
