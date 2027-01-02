//! 🌐 Cluaiz REST & Streaming API Server (`api/`)
//! Single unified HTTP/SSE gateway.

pub mod auth;
pub mod auth_guard;
pub mod auth_oidc;
pub mod boot;
pub mod cep;
pub mod handlers;
pub mod native;
pub mod providers;

/// providers.json lists at least one provider (a cheap check before reading a chat request twice)
pub fn providers_configured() -> bool {
    std::fs::metadata(cluaiz_core::providers::Providers::path()).is_ok_and(|m| m.len() > 20)
}
pub mod routes;
pub mod state;
pub mod update;
pub mod url_resolver;
pub mod utils;
pub mod voice;

use axum::Router;
pub use state::AppState;
use std::sync::Arc;

pub fn create_router(state: AppState) -> Router {
    let shared_state = Arc::new(state);
    routes::build_api_router(shared_state)
}

/// Live chat-model load notices (`cluaiz_runtime::load_events`) become Engine events
/// (`model.load_started`, `model.load_step`, … , `model.unloaded`)
async fn forward_load_events() {
    use tokio::sync::broadcast::error::RecvError;
    let mut events = cluaiz_runtime::load_events::subscribe();
    loop {
        match events.recv().await {
            Ok(event) => cluaiz_cep::events::publish(event.name(), event.to_json()),
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        }
    }
}

/// Boots and runs the unified HTTP/SSE daemon server.
pub async fn run_daemon() -> anyhow::Result<()> {
    run_daemon_with_native_endpoint(None).await
}

/// The explicit native mode serves the same router without opening a TCP listener.
pub async fn run_daemon_with_native_endpoint(endpoint: Option<String>) -> anyhow::Result<()> {
    cluaiz_runtime::report_previous_abort();
    let native = endpoint.as_deref().map(native::NativeListener::bind).transpose()?;
    let state = Arc::new(boot::boot());
    let host = state.host.clone();
    let perms = cluaiz_security::PermissionSchema::load();
    let session_token = state.session_token.clone();
    // Before a chat or an automation of an organisation looks for its folder
    let _ = tokio::task::spawn_blocking(cluaiz_agents::memory::directory::make_homes).await;
    cep::extensions::start(&state);
    cluaiz_cep::events::publish("engine.started", serde_json::json!({ "version": env!("CARGO_PKG_VERSION") }));
    tokio::spawn(forward_load_events());
    tokio::spawn(cep::methods::orgs::removal_job());
    tokio::spawn(handlers::embedding_index::run_queue(host.clone()));
    let app = routes::build_api_router(state);

    // Optional background async warmup if lazy_load_model is disabled (never blocks daemon port binding)
    let warmup = if !perms.lazy_load_model {
        let host_clone = host.clone();
        let perms_clone = perms.clone();
        Some(tokio::spawn(async move {
            if let Some(model_path) =
                crate::utils::slots::resolve_model_path(&perms_clone, "chat_slot")
            {
                let model_id = perms_clone
                    .active_slots
                    .get("chat_slot")
                    .and_then(|s| s.model_id.as_deref())
                    .unwrap_or("default");
                match host_clone
                    .ensure_loaded(model_id, &model_path, &cluaiz_core::Settings::current())
                    .await
                {
                    Ok(_) => tracing::info!("🚀 [EngineHost] Warmup load done: {:?}", model_path),
                    Err(e) => tracing::warn!("⚠️ [EngineHost] Warmup skipped: {}", e),
                }
            }
        }))
    } else { None };
    let result: anyhow::Result<()> = async {
        if let Some(listener) = native {
            tracing::info!("Cluaiz API using explicit local native endpoint");
            listener.serve(app, session_token, shutdown_signal()).await
        } else {
            let port = api_port(&perms);
            let host_ip = std::env::var("CLUAIZ_HOST").unwrap_or_else(|_| perms.api_host.clone());
            let addr = format!("{}:{}", host_ip, port);
            let listener = tokio::net::TcpListener::bind(&addr).await.map_err(|e| bind_error(&addr, port, e))?;
            tracing::info!("🌐 Cluaiz API Server running on http://{}", addr);
            // The caller's address reaches handlers that ask for it (a webhook's `trigger.remote`)
            let app = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
            axum::serve(listener, app).with_graceful_shutdown(shutdown_signal()).await?;
            Ok(())
        }
    }.await;
    if let Some(task) = warmup {
        task.abort();
        let _ = task.await;
    }
    host.close_runner().await;
    tokio::task::spawn_blocking(cluaiz_media::documents::release_native_providers).await??;
    result?;
    Ok(())
}

/// A failed bind in words a user can act on: a busy port (8000 is a common development port) names
/// the setting that changes it.
fn bind_error(addr: &str, port: u16, error: std::io::Error) -> anyhow::Error {
    match error.kind() {
        std::io::ErrorKind::AddrInUse => anyhow::anyhow!(
            "port {port} is already in use by another program. Stop that program, or choose another port: `cluaiz permission port <number>` (or set CLUAIZ_PORT for one run)"
        ),
        std::io::ErrorKind::PermissionDenied => anyhow::anyhow!(
            "no permission to listen on {addr}. Choose a port above 1024: `cluaiz permission port <number>`"
        ),
        std::io::ErrorKind::AddrNotAvailable => anyhow::anyhow!(
            "{addr} is not an address of this computer. Set the host in permission.json (api_host) or CLUAIZ_HOST"
        ),
        _ => anyhow::anyhow!("cannot listen on {addr}: {error}"),
    }
}

async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::warn!("Cannot listen for API shutdown: {error}");
        std::future::pending::<()>().await;
    }
    voice::CLOSING.notify_waiters();
}

/// Port the API server listens on: `CLUAIZ_PORT`, else permission.json `api_port`.
pub fn api_port(perms: &cluaiz_security::PermissionSchema) -> u16 {
    std::env::var("CLUAIZ_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(perms.api_port)
}
