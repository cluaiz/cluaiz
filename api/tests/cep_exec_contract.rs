//! `system.exec` (O1) and the input checks of `models.download` / `/api/pull` (O6) through the
//! real router. The exec policy is changed in the test state only, never in a saved permission.json.
mod support;
use anyhow::{anyhow, ensure, Result};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

fn echo() -> Value {
    if cfg!(windows) {
        json!({ "program": "cmd", "args": ["/C", "echo", "cep-exec"] })
    } else {
        json!({ "program": "sh", "args": ["-c", "echo cep-exec"] })
    }
}

#[tokio::test]
async fn test_exec_asks_the_owner_for_every_call_and_refuses_a_shell_line() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let state = cluaiz_api::AppState::new_test_state(workspace.path().to_owned());
    let router = cluaiz_api::create_router(state.clone());

    // Every call asks; the approval covers that call only
    for _ in 0..2 {
        let asked = support::cep(&router, "system.exec", echo()).await?.err().ok_or_else(|| anyhow!("ran without approval"))?;
        ensure!(asked["code"] == -32003, "{asked}");
        let id = asked["data"]["approval_id"].as_str().ok_or_else(|| anyhow!("no approval id: {asked}"))?.to_string();
        support::cep(&router, "approvals.approve", json!({ "approval_id": id })).await?.map_err(|e| anyhow!("{e}"))?;
        let mut again = echo();
        again["_meta"] = json!({ "approval": id });
        let ran = support::cep(&router, "system.exec", again).await?.map_err(|e| anyhow!("{e}"))?;
        ensure!(ran["exit_code"] == 0 && ran["stdout"].as_str().unwrap_or("").contains("cep-exec"), "{ran}");
    }

    // A shell line is refused until the user allows it
    let line = json!({ "command": "echo cep-exec" });
    let refused = support::cep(&router, "system.exec", line.clone()).await?.err().ok_or_else(|| anyhow!("shell line ran"))?;
    ensure!(refused["code"] == -32602, "{refused}");
    let both = support::cep(&router, "system.exec", json!({ "program": "x", "command": "y" })).await?.err().ok_or_else(|| anyhow!("accepted both forms"))?;
    ensure!(both["code"] == -32602, "{both}");

    {
        let mut schema = state.permission_schema.write().await;
        schema.exec.allow_shell = true;
        schema.exec.without_approval = true;
    }
    let ran = support::cep(&router, "system.exec", line).await?.map_err(|e| anyhow!("{e}"))?;
    ensure!(ran["stdout"].as_str().unwrap_or("").contains("cep-exec"), "{ran}");
    Ok(())
}

#[tokio::test]
async fn test_download_and_pull_refuse_an_empty_model_before_any_request() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace.path().to_owned()));
    let refused = support::cep(&router, "models.download", json!({ "model": "  " })).await?.err().ok_or_else(|| anyhow!("started a task"))?;
    ensure!(refused["code"] == -32602, "{refused}");

    let request = Request::builder()
        .method("POST")
        .uri("/api/pull")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test_session_token")
        .body(Body::from(json!({ "model": "" }).to_string()))?;
    let response = router.oneshot(request).await?;
    ensure!(response.status() == StatusCode::BAD_REQUEST, "{}", response.status());
    let body: Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), usize::MAX).await?)?;
    ensure!(body["error"].is_string(), "{body}");
    Ok(())
}

// Run in-process so the terminal replay test requires no listening socket.
async fn rpc(router: &axum::Router, method: &str, params: Value) -> Result<Result<Value, Value>> {
    let body = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    let request = Request::post("/v1/cep")
        .header("content-type", "application/json")
        .header("authorization", "Bearer test_session_token")
        .body(Body::from(body.to_string()))?;
    let response = router.clone().oneshot(request).await?;
    ensure!(response.status() == StatusCode::OK, "{}", response.status());
    let reply: Value = serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 1048576).await?)?;
    Ok(match reply.get("error") {
        Some(error) => Err(error.clone()),
        None => Ok(reply["result"].clone()),
    })
}

#[tokio::test]
async fn terminal_task_requires_approval_and_replays_only_output() -> Result<()> {
    let workspace = tempfile::tempdir()?;
    let state = cluaiz_api::AppState::new_test_state(workspace.path().to_owned());
    let router = cluaiz_api::create_router(state);
    let mut request = echo();
    request["background"] = json!(true);
    let ask = rpc(&router, "system.exec", request.clone()).await?.err().ok_or_else(|| anyhow!("missing approval"))?;
    ensure!(ask["code"] == -32003, "{ask}");
    let id = &ask["data"]["approval_id"];
    rpc(&router, "approvals.approve", json!({"approval_id":id})).await?.map_err(|e| anyhow!("{e}"))?;
    request["_meta"] = json!({"approval":id});
    let start = rpc(&router, "system.exec", request).await?.map_err(|e| anyhow!("{e}"))?;
    let task = &start["task"]["task_id"];
    ensure!(task.is_string(), "{start}");
    let result = rpc(&router, "tasks.result", json!({"task_id":task,"wait_ms":10000})).await?.map_err(|e| anyhow!("{e}"))?;
    ensure!(result["exit_code"] == 0, "{result}");
    let events = rpc(&router, "tasks.get", json!({"task_id":task,"after":0})).await?.map_err(|e| anyhow!("{e}"))?;
    ensure!(events["events"].to_string().contains("cep-exec"), "{events}");
    let next = rpc(&router, "tasks.get", json!({"task_id":task,"after":events["next"]})).await?.map_err(|e| anyhow!("{e}"))?;
    ensure!(next["events"] == json!([]), "{next}");
    Ok(())
}

#[tokio::test]
async fn terminal_task_interactive_prompt_and_exit() -> Result<()> {
    let dir = tempfile::Builder::new().prefix("terminal space ").tempdir()?;
    let state = cluaiz_api::AppState::new_test_state(dir.path().to_owned());
    let router = cluaiz_api::create_router(state.clone());
    let line = if cfg!(windows) {
        format!(r#"cd /d "{}" && set /p answer=READY: && call echo RESULT:%answer%"#, dir.path().display())
    } else {
        format!("cd '{}' && printf READY: && read answer && echo RESULT:$answer", dir.path().display())
    };
    let mut req = json!({"command":line,"background":true,"interactive":true});
    ensure!(rpc(&router, "system.exec", req.clone()).await?.is_err());
    state.permission_schema.write().await.exec.allow_shell = true;
    let ask = rpc(&router, "system.exec", req.clone()).await?.unwrap_err();
    ensure!(ask["code"] == -32003, "{ask}");
    let id = &ask["data"]["approval_id"];
    rpc(&router, "approvals.approve", json!({"approval_id":id})).await?.map_err(|e| anyhow!("{e}"))?;
    req["_meta"] = json!({"approval":id});
    let start = rpc(&router, "system.exec", req).await?.map_err(|e| anyhow!("{e}"))?;
    let task = &start["task"]["task_id"];
    let get = json!({"task_id":task,"after":0});
    let mut output = String::new();
    for _ in 0..100 {
        let view = rpc(&router, "tasks.get", get.clone()).await?.unwrap();
        output = view["events"].as_array().unwrap().iter().filter_map(|e| e["output"].as_str()).collect();
        if output.contains("READY:") || view["status"] != "working" { break; }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    ensure!(output.contains("READY:"), "prompt: {output:?}");
    let packet = json!({"task_id":task,"data":"hello\r"});
    rpc(&router, "system.terminal_input", packet.clone()).await?.map_err(|e| anyhow!("{e}"))?;
    let result = rpc(&router, "tasks.result", json!({"task_id":task,"wait_ms":10000})).await?.map_err(|e| anyhow!("{e}"))?;
    ensure!(result["exit_code"] == 0, "{result}");
    let view = rpc(&router, "tasks.get", get).await?.unwrap();
    let text: String = view["events"].as_array().unwrap().iter().filter_map(|e| e["output"].as_str()).collect();
    ensure!(text.contains("RESULT:hello"), "{text:?}");
    ensure!(rpc(&router, "system.terminal_input", packet).await?.is_err());
    Ok(())
}

// Run with --include-ignored on a host with Node and free local port 8011.
#[tokio::test]
#[ignore = "requires Node and exclusive use of loopback port 8011"]
async fn terminal_task_server_restart() -> Result<()> {
    let dir = tempfile::Builder::new().prefix("terminal server ").tempdir()?;
    std::fs::write(dir.path().join("server.cjs"), r#"
        const server = require('http').createServer((req, res) => res.end('terminal-ok'));
        server.listen(8011,'127.0.0.1',()=>console.log('LISTENING'));
        setTimeout(()=>process.exit(1),30000);
    "#)?;
    let state = cluaiz_api::AppState::new_test_state(dir.path().to_owned());
    state.permission_schema.write().await.exec.allow_shell = true;
    let router = cluaiz_api::create_router(state);
    let cd = if cfg!(windows) { "cd /d" } else { "cd" };
    let line = format!(r#"{cd} "{}" && node server.cjs"#, dir.path().display());
    for _ in 0..2 {
        drop(std::net::TcpListener::bind("127.0.0.1:8011")?);
        let mut req = json!({"command":line,"background":true,"interactive":true});
        let ask = rpc(&router, "system.exec", req.clone()).await?.unwrap_err();
        let id = &ask["data"]["approval_id"];
        rpc(&router, "approvals.approve", json!({"approval_id":id})).await?.unwrap();
        req["_meta"] = json!({"approval":id});
        let start = rpc(&router, "system.exec", req).await?.unwrap();
        let task = &start["task"]["task_id"];
        let params = json!({"task_id":task});
        let mut listening = false;
        for _ in 0..160 {
            let view = rpc(&router, "tasks.get", params.clone()).await?.unwrap();
            if view["events"].to_string().contains("LISTENING") { listening = true; break; }
            ensure!(view["status"] == "working", "{view}");
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        ensure!(listening, "Server did not start");
        let response = reqwest::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(4)).build()?
            .get("http://127.0.0.1:8011/").send().await?.text().await?;
        ensure!(response == "terminal-ok");
        rpc(&router, "tasks.cancel", params).await?.unwrap();
        for _ in 0..100 {
            if std::net::TcpListener::bind("127.0.0.1:8011").is_ok() { break; }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        drop(std::net::TcpListener::bind("127.0.0.1:8011")?);
    }
    Ok(())
}
