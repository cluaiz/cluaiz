//! `web.*`: websites and external APIs for a project's sources, read by the Engine itself
//! (`cluaiz_agents::web`). No plugin has to be installed.

use crate::cep::{roots, CallCtx};
use cluaiz_agents::plugins::http::{self, connection::Scope as Project};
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

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RequestParams {
    /// The https address, without a key or password in it
    url: String,
    /// GET (default), HEAD, OPTIONS, POST, PUT, PATCH or DELETE
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<String>,
    /// Up to 64 `[name, value]` text pairs added to the address
    #[serde(skip_serializing_if = "Option::is_none")]
    query: Option<Vec<[String; 2]>>,
    /// Accept, Accept-Language, If-Match, If-None-Match, If-Modified-Since, Idempotency-Key
    #[serde(skip_serializing_if = "Option::is_none")]
    headers: Option<std::collections::BTreeMap<String, String>>,
    /// The JSON body of a write; use one of `json`, `text` and `form`
    #[serde(skip_serializing_if = "Option::is_none")]
    json: Option<Value>,
    /// The plain text body of a write
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// The form fields of a write, as `[name, value]` pairs
    #[serde(skip_serializing_if = "Option::is_none")]
    form: Option<Vec<[String; 2]>>,
    /// A saved key of this project, as `web.connections` lists it; the Engine adds the key itself
    #[serde(skip_serializing_if = "Option::is_none")]
    connection: Option<String>,
    /// 1 to 20000 (default 10000)
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u64>,
    /// Most bytes of the answer, 1 to 65536 (default 16384)
    #[serde(skip_serializing_if = "Option::is_none")]
    max_bytes: Option<u64>,
    /// `{parameter, first, pages}`: up to 8 numbered pages of a GET without a key
    #[serde(skip_serializing_if = "Option::is_none")]
    pagination: Option<Value>,
    /// The project folder (default: the workspace)
    #[serde(skip_serializing)]
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConnectParams {
    /// A short name for the key, e.g. `shop`: letters, digits, `-` and `_`. Saving it again replaces it
    name: String,
    /// The only place the key is sent to, e.g. `https://api.example.com`: no path
    origin: String,
    /// `bearer`, `api_key` (the X-API-Key header), `basic` (`secret` is `user:password`) or `api_key_query`
    kind: String,
    /// The methods the key may be used with, e.g. `["GET"]`
    methods: Vec<String>,
    /// The key, 8 to 2048 characters. No method returns it
    secret: String,
    /// The query parameter of the key, only for `api_key_query`
    parameter: Option<String>,
    /// The project folder (default: the workspace)
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DisconnectParams {
    /// The key's name, e.g. `shop`
    name: String,
    /// The project folder (default: the workspace)
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ConnectionsParams {
    /// The project folder (default: the workspace)
    path: Option<String>,
}

/// The project folder of a call, for a caller who may work on its sources
async fn project(ctx: &CallCtx, call: &Call, path: Option<&str>) -> Result<PathBuf, CepError> {
    let workspace = ctx.state.current_workspace_dir.read().await.clone();
    let dir = roots::resolve(path.unwrap_or("."), &workspace, false)?;
    call.check_write(&dir)?;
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

/// The registered project of a call that uses or saves its keys: only for the owner
async fn keys(ctx: &CallCtx, call: &Call, path: Option<&str>) -> Result<Project, CepError> {
    if !call.principal.owner {
        return Err(CepError::forbidden("owner"));
    }
    let dir = project(ctx, call, path).await?;
    Project::owner(&dir, true).map_err(|error| CepError::unavailable("project_unavailable", error.to_string()))
}

/// Sends the request. A write, and any call with a saved key, first needs the approval of exactly
/// this call, as `tools.call` does for the `http-request` plugin
async fn request(ctx: CallCtx, call: Call, p: RequestParams) -> Result<Value, CepError> {
    let wrong = |error: anyhow::Error| roots::invalid("params", &error.to_string());
    let input = serde_json::to_value(&p).map_err(|error| wrong(error.into()))?;
    let scope = if http::needs_project(&input) {
        Some(keys(&ctx, &call, p.path.as_deref()).await?)
    } else {
        project(&ctx, &call, p.path.as_deref()).await?;
        None
    };
    let label = http::description(&input).map_err(wrong)?;
    http::check(&input, scope.as_ref()).map_err(wrong)?;
    if http::protected(&input) {
        call.require_approval(&label)?;
    }
    http::call(input, scope).await.map_err(|error| CepError::unavailable("web_unavailable", error.to_string()))
}

/// Saves a key under its name, or removes it when `definition` is empty
fn save(project: &Project, name: &str, definition: &str) -> Result<Value, CepError> {
    let reference = format!("connection:{}:{name}", project.project_id());
    let config = cluaiz_core::EnvironmentManager::current().config_dir();
    project.save(&config, &reference, definition).map_err(|error| match error.downcast_ref::<std::io::Error>() {
        Some(file) => CepError::unavailable("settings_unavailable", file.to_string()),
        None => roots::invalid("params", &error.to_string()),
    })?;
    Ok(json!({ "connection": reference }))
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
        )
        .add(
            "web.request",
            Meta::new(Scope::Exec, "Call an external API; a write, and any call with a saved key, asks the user first. No plugin is needed")
                .error(-32602, "invalid_params", "The input is not allowed, or the saved key is not for this address or method; nothing was sent")
                .error(-32002, "forbidden", "The caller is no member of the project, or is not the owner and names a saved key")
                .error(-32003, "approval_required", "A write or a call with a key: the user approves this exact call, then it is sent again with `_meta.approval`")
                .error(-32010, "project_unavailable", "A saved key needs a registered project of the active organisation")
                .example(
                    json!({ "url": "https://api.example.com/orders/7" }),
                    json!({ "status": "response", "http_status": 200, "content_type": "application/json", "truncated": false, "headers": {}, "json": { "id": 7, "state": "sent" } }),
                ),
            request,
        )
        .add(
            "web.connections",
            Meta::new(Scope::Read, "The names of a project's saved API keys, never the keys")
                .owner_only()
                .error(-32010, "project_unavailable", "The folder is no registered project of the active organisation")
                .example(json!({}), json!({ "project_id": "p-1", "connections": ["connection:p-1:shop"] })),
            |ctx: CallCtx, call: Call, p: ConnectionsParams| async move {
                let project = keys(&ctx, &call, p.path.as_deref()).await?;
                let names: Vec<String> = project.list(&cluaiz_core::EnvironmentManager::current().config_dir()).into_iter().map(|key| key.name).collect();
                Ok(json!({ "project_id": project.project_id(), "connections": names }))
            },
        )
        .add(
            "web.connect",
            Meta::new(Scope::Write, "Save an API key for a project; the Engine sends it only to its origin, with its methods, after an approval")
                .no_mcp()
                .owner_only()
                .error(-32602, "invalid_params", "A wrong name, origin, kind, method or key; nothing was saved")
                .error(-32010, "project_unavailable", "The folder is no registered project of the active organisation")
                .error(-32010, "settings_unavailable", "The file of the saved keys is damaged or cannot be written; nothing was changed")
                .example(
                    json!({ "name": "shop", "origin": "https://api.example.com", "kind": "bearer", "methods": ["GET"], "secret": "sk-..." }),
                    json!({ "connection": "connection:p-1:shop" }),
                ),
            |ctx: CallCtx, call: Call, p: ConnectParams| async move {
                let project = keys(&ctx, &call, p.path.as_deref()).await?;
                let mut definition = json!({ "origin": p.origin, "kind": p.kind, "methods": p.methods, "secret": p.secret });
                if let Some(parameter) = p.parameter {
                    definition["parameter"] = json!(parameter);
                }
                save(&project, &p.name, &definition.to_string())
            },
        )
        .add(
            "web.disconnect",
            Meta::new(Scope::Write, "Remove a project's saved API key")
                .no_mcp()
                .owner_only()
                .error(-32602, "invalid_params", "A wrong name")
                .error(-32010, "project_unavailable", "The folder is no registered project of the active organisation")
                .error(-32010, "settings_unavailable", "The file of the saved keys is damaged or cannot be written; nothing was changed")
                .example(json!({ "name": "shop" }), json!({ "connection": "connection:p-1:shop" })),
            |ctx: CallCtx, call: Call, p: DisconnectParams| async move { save(&keys(&ctx, &call, p.path.as_deref()).await?, &p.name, "") },
        );
}
