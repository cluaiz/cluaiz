//! What a model is sent when the user asks it to remember something and an installed tool also fits
//! the message, read from the request that a provider on a local port receives. `CLUAIZ_HOME` is a
//! temporary folder (this file holds one test, so no other test in the process reads it).

mod support;

use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

const REPLY: &str = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Done.\"},\"index\":0}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\",\"index\":0}]}\n\ndata: [DONE]\n\n";

/// Before: a message that suggested a tool ("our shop", with a tool named shop) lost the line that
/// says to call `remember`, and models answered "noted" with nothing kept.
#[tokio::test]
async fn a_suggested_tool_does_not_take_the_place_of_the_remember_line() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    std::env::set_var("CLUAIZ_HOME", home.path());
    let bodies = Arc::new(Mutex::new(Vec::<String>::new()));
    let kept = bodies.clone();
    let provider = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |body: String| async move {
            kept.lock().unwrap().push(body);
            ([("content-type", "text/event-stream")], REPLY)
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/v1", listener.local_addr()?);
    tokio::spawn(async move { axum::serve(listener, provider).await });
    let config = home.path().join("config");
    std::fs::create_dir_all(&config)?;
    let providers = json!({ "providers": { "fake": { "base_url": url, "auth": "none", "models": { "m": { "context": 32768 } } } } });
    std::fs::write(config.join("providers.json"), serde_json::to_vec(&providers)?)?;

    let workspace = tempfile::tempdir()?;
    cluaiz_agents::ToolsEngine::set_workspace_dir(workspace.path().to_owned());
    cluaiz_agents::ToolsInstaller::add_http_mcp("shop", "http://127.0.0.1:1/mcp", &[])?;
    let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace.path().to_owned()));
    let session = support::cep(&router, "sessions.create", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?;
    let request = json!({ "model": "fake/m", "session_id": session["id"], "messages": [{ "role": "user", "content": "Remember this for our shop: a broken lamp is replaced." }] });
    let (status, body) = support::post(&router, "/v1/chat/completions", request).await?;
    anyhow::ensure!(status.is_success(), "{status}: {body}");

    let sent: Value = serde_json::from_str(bodies.lock().unwrap().first().ok_or_else(|| anyhow::anyhow!("nothing was sent"))?)?;
    let messages = sent["messages"].to_string();
    assert!(messages.contains("Also installed: shop"), "the tool is suggested: {messages}");
    assert!(messages.contains("call remember first"), "the line about remember is there too: {messages}");
    assert!(sent["tools"].to_string().contains("\"remember\""), "the tool is offered: {}", sent["tools"]);
    Ok(())
}
