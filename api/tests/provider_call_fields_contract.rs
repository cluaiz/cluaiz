//! A Gemini thought signature through the real `/v1/chat/completions` path, against a fake
//! provider on a local port: the client gets the signature with a call it runs itself, and the
//! next request it sends back hands the signature to the provider again, also when that request's
//! history is compacted and rendered a second time. The fake answers with the
//! recorded Gemini stream (`src/providers/tests/fixtures/gemini_thoughts_then_call.sse`); no key
//! and no model are needed. `CLUAIZ_HOME` is a temporary folder (this file holds one test, so no
//! other test in the process reads it).

mod support;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

const GEMINI_STREAM: &str = include_str!("../src/providers/tests/fixtures/gemini_thoughts_then_call.sse");
const PLAIN_STREAM: &str = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Done.\"},\"index\":0}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\",\"index\":0}]}\n\ndata: [DONE]\n\n";

/// Answers request n with `answers[n]` (the last again after the list) as an event stream and
/// keeps each request's body
fn fake_provider(answers: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = bodies.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for (index, stream) in listener.incoming().flatten().enumerate() {
            let mut stream = stream;
            let mut request = Vec::new();
            let mut buffer = [0u8; 8192];
            loop {
                let read = stream.read(&mut buffer).unwrap_or(0);
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&request).into_owned();
            kept.lock().unwrap().push(text.split_once("\r\n\r\n").map(|(_, body)| body.to_string()).unwrap_or_default());
            let body = answers[index.min(answers.len() - 1)];
            let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (url, bodies)
}

#[tokio::test]
async fn a_gemini_signature_goes_to_the_client_and_back_to_the_provider() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    std::env::set_var("CLUAIZ_HOME", home.path());
    let (url, bodies) = fake_provider(vec![GEMINI_STREAM, PLAIN_STREAM]);
    // A provider behind its own URL that says it speaks Gemini's format (`compat.thinking`)
    let config = home.path().join("config");
    std::fs::create_dir_all(&config)?;
    let providers = json!({ "providers": { "fake": { "base_url": url, "auth": "none", "compat": { "thinking": "gemini" }, "models": { "gemini-3-test": { "context": 8192 } } } } });
    std::fs::write(config.join("providers.json"), serde_json::to_vec(&providers)?)?;
    let workspace = tempfile::tempdir()?;
    let router = cluaiz_api::create_router(cluaiz_api::AppState::new_test_state(workspace.path().to_owned()));
    let tools = json!([{ "type": "function", "function": { "name": "list_dir", "description": "Lists a folder", "parameters": { "type": "object", "properties": { "path": { "type": "string" } } } } }]);

    // 1. The provider calls the client's tool: the client gets the call with its signature
    let (status, body) = support::post(&router, "/v1/chat/completions", json!({ "model": "fake/gemini-3-test", "messages": [{ "role": "user", "content": "list it" }], "tools": tools })).await?;
    anyhow::ensure!(status.is_success(), "{status}: {body}");
    let answer: Value = serde_json::from_str(&body)?;
    let call = answer["choices"][0]["message"]["tool_calls"][0].clone();
    assert_eq!(call["function"]["name"], "list_dir", "{answer}");
    assert_eq!(call["extra_content"]["google"]["thought_signature"], "EpsDCpgDAWkU…", "the client gets the signature: {answer}");

    // 2. The client sends the call back with its result: the provider gets the signature again
    let messages = json!([
        { "role": "user", "content": "list it" },
        { "role": "assistant", "content": "", "tool_calls": [call] },
        { "role": "tool", "tool_call_id": call["id"], "content": "a.txt" }
    ]);
    let (status, body) = support::post(&router, "/v1/chat/completions", json!({ "model": "fake/gemini-3-test", "messages": messages, "tools": tools })).await?;
    anyhow::ensure!(status.is_success(), "{status}: {body}");
    let sent: Value = serde_json::from_str(&bodies.lock().unwrap()[1])?;
    let assistant = sent["messages"].as_array().unwrap().iter().find(|m| m["tool_calls"].is_array()).cloned().unwrap_or_default();
    assert_eq!(assistant["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "EpsDCpgDAWkU…", "the provider gets it back: {sent}");

    // 3. The same in a chat whose ledger holds an old tool hint, with a policy that compacts it:
    // the history is rendered again, and the signature is still there
    let session = support::cep(&router, "sessions.create", json!({})).await?.map_err(|error| anyhow::anyhow!("{error}"))?;
    let chat = session["id"].as_str().unwrap_or_default().to_string();
    let key = cluaiz_agents::turn_key("list it", 0);
    let mut ledger = cluaiz_agents::ChatLedger::default();
    ledger.set_turn(cluaiz_agents::TurnRecord { key: key.clone(), block: "OLDHINT ".repeat(800), ..Default::default() });
    cluaiz_agents::ChatLedger::put(&chat, ledger);
    let request = json!({ "model": "fake/gemini-3-test", "messages": messages, "tools": tools, "session_id": chat, "context_policy": { "recent_turns_min": 0, "compact_at_pct": 1, "compact_to_pct": 0 } });
    let (status, body) = support::post(&router, "/v1/chat/completions", request).await?;
    anyhow::ensure!(status.is_success(), "{status}: {body}");
    assert!(cluaiz_agents::ChatLedger::get(&chat).record(&key).is_none_or(|turn| turn.block.is_empty()), "the old hint was compacted away");
    let sent: Value = serde_json::from_str(&bodies.lock().unwrap()[2])?;
    assert!(!sent.to_string().contains("OLDHINT"), "the request is the second rendering: {sent}");
    let assistant = sent["messages"].as_array().unwrap().iter().find(|m| m["tool_calls"].is_array()).cloned().unwrap_or_default();
    assert_eq!(assistant["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "EpsDCpgDAWkU…", "the provider gets it back after compaction: {sent}");
    Ok(())
}
