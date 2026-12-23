//! `context.preview` through the real router: what it reports of a project is only for who may read
//! it. The model is a provider's, which is never asked.
use anyhow::{Context, Result};
use axum::{body::Body, http::Request, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(router: &Router, token: &str, method: &str, params: Value) -> Result<Value> {
    let request = Request::builder().method("POST").uri("/v1/cep")
        .header("content-type", "application/json").header("authorization", format!("Bearer {token}"))
        .body(Body::from(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string()))?;
    let response = router.clone().oneshot(request).await?;
    Ok(serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await?)?)
}

#[test]
fn a_key_does_not_see_the_sources_of_the_owner() -> Result<()> {
    if std::env::var("CLUAIZ_PREVIEW_CHILD").ok().as_deref() != Some("1") {
        let home = tempfile::tempdir()?;
        let reply = std::process::Command::new(std::env::current_exe()?)
            .args(["a_key_does_not_see_the_sources_of_the_owner", "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", home.path()).env("CLUAIZ_PREVIEW_CHILD", "1").output()?;
        assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        return Ok(());
    }
    tokio::runtime::Runtime::new()?.block_on(async {
        let workspace = cluaiz_core::EnvironmentManager::current().global_dir.join("workspace");
        let source = workspace.join("sources/websites/plans/source.json");
        std::fs::create_dir_all(source.parent().context("folder")?)?;
        std::fs::write(source, json!({ "format": "cluaiz.source/1", "kind": "website", "name": "Secret plans", "note": "", "created": "2026-12-23T10:00:00Z",
            "website": { "start": "https://acme.com/", "pages": [{ "url": "https://acme.com/", "title": "Plans", "file": "home.md" }] } }).to_string())?;
        cluaiz_agents::ToolsEngine::set_workspace_dir(workspace.clone());
        let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace));
        let owner = "test_session_token";
        let set = call(&router, owner, "providers.set", json!({ "name": "fake", "base_url": "http://127.0.0.1:1/v1", "api_key": "fixture", "models": { "m": { "context": 32768 } } })).await?;
        assert!(set.get("result").is_some(), "{set}");
        let made = call(&router, owner, "tokens.create", json!({ "name": "ci", "scopes": ["read"] })).await?;
        let token = made["result"]["token"].as_str().with_context(|| made.to_string())?.to_owned();
        let preview = json!({ "chat_id": "c1", "request": { "model": "fake/m", "messages": [{ "role": "user", "content": "Hi" }] } });
        let seen = call(&router, owner, "context.preview", preview.clone()).await?;
        assert!(seen["result"].to_string().contains("Secret plans"), "{seen}");
        let hidden = call(&router, &token, "context.preview", preview).await?;
        assert!(hidden.get("result").is_some(), "{hidden}");
        assert!(!hidden.to_string().contains("Secret plans"), "{hidden}");
        Ok(())
    })
}
