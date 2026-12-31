//! `chat.cancel` while a chat waits for an approval and while its tool runs: the answer ends at once, the
//! approval is gone, the command is ended with what it started, and its result reaches nobody. The same for a
//! command of an agent that the model asked. Against a fake provider on a local port, without a key or a model.
//! `CLUAIZ_HOME` is a temporary folder (this file holds one test).

mod support;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use serde_json::{json, Value};

/// Answers request n with `answers[n]` and keeps each request's body
fn fake_provider(answers: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = bodies.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (index, mut stream) in listener.incoming().flatten().enumerate() {
            let (mut request, mut buffer) = (Vec::new(), [0u8; 8192]);
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request);
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, _)| {
                    let length = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()));
                    request.len() >= head.len() + 4 + length.unwrap_or(0)
                });
                if read == 0 || whole {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&request).into_owned();
            kept.lock().unwrap().push(text.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default());
            let body = &answers[index.min(answers.len() - 1)];
            let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (url, bodies)
}

fn sse(delta: Value, reason: &str) -> String {
    let chunk = |delta: Value, reason: Value| format!("data: {}\n\n", json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] }));
    format!("{}{}data: [DONE]\n\n", chunk(delta, Value::Null), chunk(json!({}), json!(reason)))
}

fn call(name: &str, arguments: Value) -> String {
    sse(json!({ "role": "assistant", "tool_calls": [{ "index": 0, "id": format!("c_{name}"), "type": "function", "function": { "name": name, "arguments": arguments.to_string() } }] }), "tool_calls")
}

async fn until(what: &str, mut test: impl AsyncFnMut() -> bool) -> anyhow::Result<()> {
    let begun = Instant::now();
    while !test().await {
        anyhow::ensure!(begun.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

async fn approvals(router: &Router) -> Vec<Value> {
    let list = support::cep(router, "approvals.list", json!({})).await.unwrap().unwrap();
    list["pending"].as_array().cloned().unwrap_or_default()
}

/// Stops the one running chat and returns its stream and how long it went on
async fn stop(router: &Router, chat: tokio::task::JoinHandle<anyhow::Result<(axum::http::StatusCode, String)>>) -> anyhow::Result<(String, Duration)> {
    let id = cluaiz_api::handlers::chat::types::ACTIVE_STREAMS.read().unwrap().keys().next().cloned();
    let stopped = Instant::now();
    support::cep(router, "chat.cancel", json!({ "stream_id": id })).await?.map_err(|e| anyhow::anyhow!("{e}"))?;
    let (_, stream) = chat.await??;
    Ok((stream, stopped.elapsed()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_an_open_approval_and_a_running_command() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    std::env::set_var("CLUAIZ_HOME", home.path());
    let workspace = tempfile::tempdir()?;
    let folder = workspace.path();
    // Says that it runs, and that it was left to run on
    #[cfg(windows)]
    let command = "Set-Content stop-began.txt x; Start-Sleep 6; Set-Content stop-late.txt x; 'the late result'";
    #[cfg(not(windows))]
    let command = "echo x > stop-began.txt; sleep 6; echo x > stop-late.txt; echo the late result";
    let runs = call("run_command", json!({ "command": command, "cwd": folder }));
    let says = |text: &str| sse(json!({ "role": "assistant", "content": text }), "stop");
    let asks_agent = call("agent_run", json!({ "name": "raman", "message": "Run it" }));
    let (url, bodies) = fake_provider(vec![runs.clone(), runs.clone(), says("Fine."), asks_agent, runs, says("Fine too.")]);
    let config = home.path().join("config");
    std::fs::create_dir_all(&config)?;
    let providers = json!({ "providers": { "fake": { "base_url": url, "auth": "none", "models": { "m": { "context": 32768, "tools": true } } } } });
    std::fs::write(config.join("providers.json"), serde_json::to_vec(&providers)?)?;
    let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace.path().to_owned()));
    let session = support::cep(&router, "sessions.create", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?["id"].clone();
    let chat = || {
        let (router, body) = (router.clone(), json!({ "model": "fake/m", "messages": [{ "role": "user", "content": "Run it" }], "session_id": session, "approval_mode": "strict", "stream": true }));
        tokio::spawn(async move { support::post(&router, "/v1/chat/completions", body).await })
    };

    let asks = chat();
    until("the approval", async || !approvals(&router).await.is_empty()).await?;
    let approval = approvals(&router).await[0]["id"].clone();
    let (_, took) = stop(&router, asks).await?;
    assert!(took < Duration::from_secs(3), "the wait for the approval went on for {took:?}");
    assert!(approvals(&router).await.is_empty(), "the approval is still shown");
    let late = support::cep(&router, "approvals.approve", json!({ "approval_id": approval })).await?;
    assert_eq!(late.unwrap_err()["data"]["type"], "approval_not_found");
    let events = support::cep(&router, "system.events", json!({})).await?.unwrap().to_string();
    assert!(events.contains("\"stopped\""), "no client was told: {events}");

    let runs = chat();
    until("the second approval", async || !approvals(&router).await.is_empty()).await?;
    support::cep(&router, "approvals.approve", json!({ "approval_id": approvals(&router).await[0]["id"] })).await?.map_err(|e| anyhow::anyhow!("{e}"))?;
    until("the command", async || folder.join("stop-began.txt").exists()).await?;
    let (stream, took) = stop(&router, runs).await?;
    assert!(took < Duration::from_secs(3), "the wait for the command went on for {took:?}");
    tokio::time::sleep(Duration::from_secs(7)).await;
    assert!(!folder.join("stop-late.txt").exists(), "the command went on");
    let log = support::cep(&router, "sessions.messages", json!({ "session_id": session })).await?.unwrap().to_string();
    assert!(!stream.contains("tool_result") && !log.contains("stdout"), "{log}");
    assert_eq!(bodies.lock().unwrap().len(), 2, "one question for each chat and none after the stop");

    // The next message of the chat goes on from there
    let (_, next) = chat().await??;
    assert!(next.contains("Fine."), "{next}");
    // Stream loops written for OpenAI read `choices[0]` of every chunk
    for chunk in next.lines().filter_map(|line| line.strip_prefix("data: ")).filter(|data| *data != "[DONE]") {
        let chunk: Value = serde_json::from_str(chunk)?;
        assert!(chunk["choices"][0]["delta"].is_object(), "a chunk without a choice: {chunk}");
    }
    let sent: Value = serde_json::from_str(bodies.lock().unwrap().last().unwrap())?;
    let messages = sent["messages"].as_array().unwrap();
    for asked in messages.iter().flat_map(|m| m["tool_calls"].as_array().cloned().unwrap_or_default()) {
        assert!(messages.iter().any(|m| m["tool_call_id"] == asked["id"]), "a call without an answer goes to the model: {sent}");
    }

    // The command of an agent that the model asked: the stop of the chat reaches it
    std::fs::remove_file(folder.join("stop-began.txt"))?;
    support::cep(&router, "agents.set", json!({ "session_id": session, "name": "raman", "description": "Runs commands", "instructions": "You are Raman." })).await?.map_err(|e| anyhow::anyhow!("{e}"))?;
    let asks = chat();
    until("the agent's command", async || {
        for approval in approvals(&router).await {
            let _ = support::cep(&router, "approvals.approve", json!({ "approval_id": approval["id"] })).await;
        }
        folder.join("stop-began.txt").exists()
    })
    .await?;
    assert_eq!(bodies.lock().unwrap().len(), 5, "the model asked the agent, and the agent the command");
    let (_, took) = stop(&router, asks).await?;
    assert!(took < Duration::from_secs(3), "the wait for the agent went on for {took:?}");
    tokio::time::sleep(Duration::from_secs(7)).await;
    assert!(!folder.join("stop-late.txt").exists(), "the agent's command went on");
    assert_eq!(bodies.lock().unwrap().len(), 5, "the agent or the chat asked its model after the stop");
    let (_, next) = chat().await??;
    assert!(next.contains("Fine too."), "{next}");
    Ok(())
}
