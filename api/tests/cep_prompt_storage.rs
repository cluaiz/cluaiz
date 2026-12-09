//! Prompt primary errors through the real router, without opening a server port.
use anyhow::{anyhow, Context, Result};
use axum::{body::Body, http::{Request, StatusCode}, Router};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn call(router: &Router, method: &str, params: Value) -> Result<Value> {
    let request = Request::builder().method("POST").uri("/v1/cep")
        .header("content-type", "application/json").header("authorization", "Bearer test_session_token")
        .body(Body::from(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string()))?;
    let response = router.clone().oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await?)?)
}

#[test]
fn primary_errors_are_cep_errors_not_defaults() -> Result<()> {
    if std::env::var("CLUAIZ_PROMPT_CEP_CHILD").ok().as_deref() != Some("1") {
        let home = tempfile::tempdir()?;
        let reply = std::process::Command::new(std::env::current_exe()?)
            .args(["primary_errors_are_cep_errors_not_defaults", "--exact", "--nocapture"])
            .env("CLUAIZ_HOME", home.path()).env("CLUAIZ_PROMPT_CEP_CHILD", "1").output()?;
        assert!(reply.status.success(), "{} {}", String::from_utf8_lossy(&reply.stdout), String::from_utf8_lossy(&reply.stderr));
        return Ok(());
    }
    tokio::runtime::Runtime::new()?.block_on(async {
        use cluaiz_agents::memory::backends::config::StorageConfig;
        let home = cluaiz_core::EnvironmentManager::current().global_dir;
        let mut config: StorageConfig = serde_json::from_value(json!({
            "stores":{"db":{"kind":"sql","url":format!("sqlite:{}",home.join("primary.db").to_string_lossy().replace('\\',"/"))},
                "offline":{"kind":"plugin","url":"http://127.0.0.1:1","connect_timeout_seconds":1}},
            "default":{"primary":"db"}
        }))?;
        config.save()?;
        cluaiz_agents::ToolsEngine::set_workspace_dir(home.join("workspace"));
        let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(home.join("workspace")));
        let get = call(&router,"prompts.get",json!({"id":"tools.hint"})).await?;
        assert_eq!(get["result"]["prompt"]["overridden"], false);
        let set = call(&router,"prompts.set",json!({"id":"tools.hint","text":"saved in primary"})).await?;
        assert_eq!(set["result"]["prompt"]["text"], "saved in primary", "{set}");
        let reset = call(&router,"prompts.reset",json!({"id":"tools.hint"})).await?;
        assert_eq!(reset["result"]["prompt"]["overridden"], false, "{reset}");
        let history = call(&router,"prompts.history",json!({"id":"tools.hint"})).await?;
        assert_eq!(history["result"]["history"][0]["text"], "saved in primary");
        let invalid = call(&router,"prompts.set",json!({"id":"tools.hint","text":""})).await?;
        assert_eq!(invalid["error"]["code"], -32602);
        config.default.primary = Some("offline".into()); config.save()?;
        for (method, params) in [
            ("prompts.get",json!({"id":"tools.hint"})), ("prompts.list",json!({})),
            ("prompts.history",json!({"id":"tools.hint"})),
            ("prompts.set",json!({"id":"tools.hint","text":"no false success"})),
            ("prompts.reset",json!({"id":"tools.hint"})),
        ] {
            let reply = call(&router,method,params).await?;
            let error = reply.get("error").context("missing CEP error")?;
            assert_eq!(error["code"], -32010, "{method}: {reply}");
            assert_eq!(error["data"]["type"], "prompt_not_read", "{method}: {reply}");
            assert!(reply.get("result").is_none());
        }
        let unknown = call(&router,"prompts.get",json!({"id":"unknown"})).await?;
        assert_eq!(unknown["error"]["code"], -32004);
        Ok::<(), anyhow::Error>(())
    }).map_err(|error| anyhow!("prompt CEP fixture: {error:#}"))
}
