//! A model that calls a loaded skill as if it were a function gets an answer at once: nobody is asked
//! to approve it, and the turn goes on. A skill that has a function named like itself is asked for and
//! run. Against a fake provider on a local port, without a key or a
//! model. `CLUAIZ_HOME` is a temporary folder (this file holds one test).

mod support;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

#[tokio::test]
async fn a_called_skill_is_answered_at_once_and_nobody_is_asked() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    std::env::set_var("CLUAIZ_HOME", home.path());
    let skill = home.path().join("tools/skills/sketches");
    std::fs::create_dir_all(&skill)?;
    std::fs::write(skill.join("SKILL.md"), "---\nname: sketches\ndescription: Draws sketches of ideas\n---\nDraw it with plain lines.\n")?;
    let scribe = home.path().join("tools/skills/scribe");
    std::fs::create_dir_all(&scribe)?;
    std::fs::write(scribe.join("SKILL.md"), "---\nname: scribe\ndescription: Writes down a recording\n---\nCall scribe with the file.\n")?;
    // Without a cmdlet on Windows: PowerShell loads a module for `echo`, which is slow on a busy runner
    let command = if cfg!(windows) { "[Console]::WriteLine('scribe-has-run')" } else { "echo scribe-has-run" };
    let package = json!({
        "id": "scribe", "name": "Scribe", "hub_type": "skill", "description": "Writes down a recording",
        "functions": [{ "name": "scribe", "description": "Writes down a recording", "parameters": { "type": "object", "properties": { "file": { "type": "string" } } } }],
        "execution": { "type": "script_runner", "command": command },
    });
    std::fs::write(scribe.join("package.json"), serde_json::to_vec(&package)?)?;
    let (scribe_url, scribe_bodies) = fake_provider(vec![
        call("load_tool", json!({ "id": "scribe" })),
        call("scribe", json!({ "file": "a.wav" })),
        sse(json!({ "role": "assistant", "content": "Written down." }), "stop"),
    ]);
    let (url, bodies) = fake_provider(vec![
        call("load_tool", json!({ "id": "sketches" })),
        call("sketches", json!({ "request": "a boat" })),
        sse(json!({ "role": "assistant", "content": "Here is the boat." }), "stop"),
    ]);
    let config = home.path().join("config");
    std::fs::create_dir_all(&config)?;
    let providers = json!({ "providers": { "fake": { "base_url": url, "auth": "none", "models": { "m": { "context": 32768, "tools": true } } },
        "scribe": { "base_url": scribe_url, "auth": "none", "models": { "m": { "context": 32768, "tools": true } } } } });
    std::fs::write(config.join("providers.json"), serde_json::to_vec(&providers)?)?;
    let workspace = tempfile::tempdir()?;
    let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace.path().to_owned()));
    let session = support::cep(&router, "sessions.create", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?;

    let request = json!({ "model": "fake/m", "messages": [{ "role": "user", "content": "Draw sketches of a boat" }], "session_id": session["id"], "approval_mode": "strict" });
    let begun = Instant::now();
    let turn = support::post(&router, "/v1/chat/completions", request);
    let (status, body) = tokio::time::timeout(Duration::from_secs(30), turn).await.map_err(|_| anyhow::anyhow!("the turn waits for an approval"))??;
    anyhow::ensure!(status.is_success(), "{status}: {body}");
    let answer: Value = serde_json::from_str(&body)?;
    let sent = bodies.lock().unwrap().clone();
    assert_eq!(sent.len(), 3, "{answer}\n{sent:#?}");
    assert!(sent[1].contains("Draw it with plain lines."), "the skill was loaded: {}", sent[1]);
    let last: Value = serde_json::from_str(&sent[2])?;
    let told = last["messages"].as_array().and_then(|m| m.last()).map(Value::to_string).unwrap_or_default();
    assert!(told.contains("is guidance, not a function"), "{told}");
    assert_eq!(answer["choices"][0]["message"]["content"], "Here is the boat.", "{answer}");
    assert!(begun.elapsed() < Duration::from_secs(30));

    // The function named like its skill: the user is asked for it, and it runs
    let session = support::cep(&router, "sessions.create", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?;
    let request = json!({ "model": "scribe/m", "messages": [{ "role": "user", "content": "Use scribe on a.wav" }], "session_id": session["id"], "approval_mode": "strict" });
    let approve = async {
        loop {
            let waiting = support::cep(&router, "approvals.list", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?;
            if let Some(id) = waiting["pending"].as_array().and_then(|all| all.first()).and_then(|one| one["id"].as_str()) {
                support::cep(&router, "approvals.approve", json!({ "approval_id": id })).await?.map_err(|error| anyhow::anyhow!("{error}"))?;
                return anyhow::Ok(());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let both = async { tokio::try_join!(support::post(&router, "/v1/chat/completions", request), approve) };
    let sent = || scribe_bodies.lock().unwrap().clone();
    let ((status, body), ()) = tokio::time::timeout(Duration::from_secs(90), both).await.map_err(|_| anyhow::anyhow!("the function was not asked for, or did not end: {:#?}", sent()))??;
    anyhow::ensure!(status.is_success(), "{status}: {body}");
    let last: Value = serde_json::from_str(sent().last().map(String::as_str).unwrap_or_default())?;
    let told = last["messages"].as_array().and_then(|m| m.last()).map(Value::to_string).unwrap_or_default();
    assert!(told.contains("scribe-has-run"), "{told}");
    Ok(())
}
