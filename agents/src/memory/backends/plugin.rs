//! A store plugin: any program that answers the store contract over HTTP with JSON-RPC 2.0. A
//! database the Engine has no adapter for (or a private one) connects this way, added from outside
//! like a tool; the Engine never links it.
//!
//! Methods (params → result):
//! - `store.last_seq` `{session}` → number
//! - `store.known_ids` `{session, ids}` → [id]
//! - `store.insert` `{session, events}` → true (events already carry id and seq; all or none)
//! - `store.page` `{session, before, limit}` → `{events, more}` (oldest first)
//! - `store.all` `{session}` → [event]
//! - `store.get_header` `{session}` → header or null; `store.put_header` `{header}` → true
//! - `store.headers` `{}` → [header]
//! - `store.delete` `{session}` → `{files, bytes}`
//! - `store.put_blob` `{hash, base64}` → true; `store.get_blob` `{hash}` → base64 or null
//! - `store.record` `{kind, id}` → body string or null; `store.delete_record` `{kind, id}` → true (also when absent)
//! - `store.put_record` `{kind, id, org_id, body}` → true (replaces); `store.records` `{kind}` → [body]
//!   (users, organisations and activity lines kept beside the sessions; `body` is JSON text)
//!
//! A bearer token, when configured, is sent as `Authorization: Bearer <token>`.

use super::{block, Backend};
use crate::memory::{events::Event, unreadable};
use cluaiz_core::later::saved;
use crate::memory::store::{SessionHeader, DeleteReport, Page};
use anyhow::{Context, Result};
use base64::Engine as _;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

pub struct PluginBackend {
    url: String,
    token: Option<String>,
    client: reqwest::Client,
    next_id: AtomicU64,
}

impl PluginBackend {
    pub fn connect(url: &str, token: Option<&str>) -> Result<Self> {
        let parsed = url::Url::parse(url).context("Not a plugin URL")?;
        anyhow::ensure!(matches!(parsed.scheme(), "http" | "https"), "A store plugin URL starts with http:// or https://");
        let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()?;
        let backend = Self { url: url.to_string(), token: token.map(str::to_string), client, next_id: AtomicU64::new(1) };
        backend.call::<Value>("store.headers", json!({})).context("The store plugin did not answer")?;
        Ok(backend)
    }

    fn call<T: DeserializeOwned>(&self, method: &str, params: Value) -> Result<T> {
        let body = json!({ "jsonrpc": "2.0", "id": self.next_id.fetch_add(1, Ordering::Relaxed), "method": method, "params": params });
        let mut request = self.client.post(&self.url).json(&body);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let method = method.to_string();
        let reply: Value = block(async move { request.send().await?.error_for_status()?.json::<Value>().await })
            .with_context(|| format!("Store plugin call {method} failed"))?;
        if let Some(error) = reply.get("error") {
            anyhow::bail!("Store plugin {method}: {}", error.get("message").and_then(Value::as_str).unwrap_or("error"));
        }
        Ok(serde_json::from_value(reply.get("result").cloned().unwrap_or(Value::Null))?)
    }
}

impl Backend for PluginBackend {
    /// `store.vector_search`: the plugin's hits, or null when it leaves search to the Engine
    fn vector_search(&self, query: &crate::memory::embeddings::VectorQuery) -> Result<Option<Vec<crate::memory::embeddings::Hit>>> {
        self.call("store.vector_search", json!({ "query": query }))
    }
    fn put_record(&self, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
        self.call::<Value>("store.put_record", json!({ "kind": kind, "id": id, "org_id": org, "body": body })).map(|_| ())
    }
    fn record(&self, kind: &str, id: &str) -> Result<Option<String>> {
        self.call("store.record", json!({ "kind": kind, "id": id }))
    }
    fn delete_record(&self, kind: &str, id: &str) -> Result<()> {
        anyhow::ensure!(self.call::<bool>("store.delete_record", json!({ "kind": kind, "id": id }))?, "Store plugin refused to delete the record");
        Ok(())
    }
    fn records(&self, kind: &str) -> Result<Vec<String>> {
        self.call("store.records", json!({ "kind": kind }))
    }
    fn last_seq(&self, session: &str) -> Result<u64> {
        self.call("store.last_seq", json!({ "session": session }))
    }
    fn known_ids(&self, session: &str, ids: &[String]) -> Result<HashSet<String>> {
        self.call("store.known_ids", json!({ "session": session, "ids": ids }))
    }
    fn insert(&self, session: &str, events: &[Event]) -> Result<()> {
        self.call::<Value>("store.insert", json!({ "session": session, "events": events })).map(|_| ())
    }
    fn page(&self, session: &str, before: Option<u64>, limit: usize) -> Result<Page> {
        let reply: Value = self.call("store.page", json!({ "session": session, "before": before, "limit": limit }))?;
        Ok(Page { events: serde_json::from_value(reply.get("events").cloned().unwrap_or(json!([])))?, more: reply.get("more").and_then(Value::as_bool).unwrap_or(false) })
    }
    fn all(&self, session: &str) -> Result<Vec<Event>> {
        self.call("store.all", json!({ "session": session }))
    }
    fn get_header(&self, session: &str) -> Result<Option<SessionHeader>> {
        let header: Value = self.call("store.get_header", json!({ "session": session }))?;
        serde_json::from_value(header).map_err(|_| unreadable::name("session", session))
    }
    fn put_header(&self, header: &SessionHeader) -> Result<()> {
        self.call::<Value>("store.put_header", json!({ "header": saved(|| serde_json::to_value(header))? })).map(|_| ())
    }
    fn headers(&self) -> Result<Vec<SessionHeader>> {
        let headers: Vec<Value> = self.call("store.headers", json!({}))?;
        let id = |header: &Value| header["id"].as_str().unwrap_or("?").to_string();
        Ok(headers.into_iter().filter_map(|header| { let id = id(&header); serde_json::from_value(header).map_err(|_| unreadable::name("session", &id)).ok() }).collect())
    }
    fn delete(&self, session: &str) -> Result<DeleteReport> {
        let reply: Value = self.call("store.delete", json!({ "session": session }))?;
        Ok(DeleteReport { files: reply.get("files").and_then(Value::as_u64).unwrap_or(0) as usize, bytes: reply.get("bytes").and_then(Value::as_u64).unwrap_or(0) })
    }
    fn put_blob(&self, hex: &str, bytes: &[u8]) -> Result<()> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        self.call::<Value>("store.put_blob", json!({ "hash": hex, "base64": encoded })).map(|_| ())
    }
    fn get_blob(&self, hex: &str) -> Result<Option<Vec<u8>>> {
        let reply: Option<String> = self.call("store.get_blob", json!({ "hash": hex }))?;
        reply.map(|b| base64::engine::general_purpose::STANDARD.decode(b).map_err(Into::into)).transpose()
    }
}

/// A store plugin in this process, over a `Backend`: for tests, and as the reference answer of
/// each method for people who write a plugin
pub fn answer(backend: &dyn Backend, method: &str, params: &Value) -> Result<Value> {
    let session = || params.get("session").and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(match method {
        "store.record" => json!(backend.record(params["kind"].as_str().context("kind")?, params["id"].as_str().context("id")?)?),
        "store.delete_record" => {
            backend.delete_record(params["kind"].as_str().context("kind")?, params["id"].as_str().context("id")?)?;
            json!(true)
        }
        "store.put_record" => {
            backend.put_record(params["kind"].as_str().context("kind")?, params["id"].as_str().context("id")?, params["org_id"].as_str().context("org_id")?, params["body"].as_str().context("body")?)?;
            json!(true)
        }
        "store.records" => json!(backend.records(params["kind"].as_str().context("kind")?)?),
        "store.last_seq" => json!(backend.last_seq(&session())?),
        "store.known_ids" => json!(backend.known_ids(&session(), &serde_json::from_value::<Vec<String>>(params["ids"].clone())?)?),
        "store.insert" => {
            backend.insert(&session(), &serde_json::from_value::<Vec<Event>>(params["events"].clone())?)?;
            json!(true)
        }
        "store.page" => {
            let page = backend.page(&session(), params.get("before").and_then(Value::as_u64), params.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize)?;
            json!({ "events": page.events, "more": page.more })
        }
        "store.all" => json!(backend.all(&session())?),
        "store.get_header" => { let header = backend.get_header(&session())?; saved(|| json!(header)) }
        "store.put_header" => {
            backend.put_header(&serde_json::from_value(params["header"].clone())?)?;
            json!(true)
        }
        "store.headers" => { let headers = backend.headers()?; saved(|| json!(headers)) }
        "store.delete" => json!(backend.delete(&session())?),
        "store.put_blob" => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(params["base64"].as_str().unwrap_or_default())?;
            backend.put_blob(params["hash"].as_str().unwrap_or_default(), &bytes)?;
            json!(true)
        }
        "store.get_blob" => json!(backend.get_blob(params["hash"].as_str().unwrap_or_default())?.map(|b| base64::engine::general_purpose::STANDARD.encode(b))),
        "store.vector_search" => json!(backend.vector_search(&serde_json::from_value(params["query"].clone())?)?),
        other => anyhow::bail!("unknown method {other}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::backends::tests::RamBackend;
    use crate::memory::backends::Generic;
    use crate::memory::store::EventStore;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::Arc;

    /// A plugin over HTTP on a free port, answering with a `RamBackend`; checks the token
    fn serve(token: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let backend = Arc::new(RamBackend::default());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let backend = backend.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut stream = stream;
                    loop {
                        let (mut length, mut authorized) = (0usize, false);
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            let lower = line.to_ascii_lowercase();
                            if let Some(v) = lower.strip_prefix("content-length:") {
                                length = v.trim().parse().unwrap_or(0);
                            }
                            if lower.trim() == format!("authorization: bearer {token}") {
                                authorized = true;
                            }
                            if line == "\r\n" {
                                break;
                            }
                        }
                        let mut body = vec![0; length];
                        reader.read_exact(&mut body).unwrap();
                        let request: Value = serde_json::from_slice(&body).unwrap();
                        let reply = if !authorized {
                            json!({ "jsonrpc": "2.0", "id": request["id"], "error": { "code": -32002, "message": "forbidden" } })
                        } else {
                            match answer(&*backend, request["method"].as_str().unwrap(), &request["params"]) {
                                Ok(result) => json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }),
                                Err(e) => json!({ "jsonrpc": "2.0", "id": request["id"], "error": { "code": -32000, "message": e.to_string() } }),
                            }
                        };
                        let text = reply.to_string();
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", text.len(), text);
                    }
                });
            }
        });
        format!("http://127.0.0.1:{port}/rpc")
    }

    #[test]
    fn test_record_delete_plugin_rejects_false_malformed_and_errors() -> Result<()> {
        for result in [json!({"result": false}), json!({"result": "true"}), json!({"error": {"message": "refused"}})] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            let address = listener.local_addr()?;
            let server = std::thread::spawn(move || -> Result<()> {
                let (mut stream, _) = listener.accept()?;
                let mut reader = BufReader::new(stream.try_clone()?);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line)?;
                    if line == "\r\n" { break; }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse::<usize>()?;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body)?;
                let request: Value = serde_json::from_slice(&body)?;
                assert_eq!(request["method"], "store.delete_record");
                assert_eq!(request["params"], json!({"kind": "note", "id": "id"}));
                let body = result.to_string();
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)?;
                Ok(())
            });
            let backend = PluginBackend { url: format!("http://{address}"), token: None,
                client: reqwest::Client::new(), next_id: AtomicU64::new(1) };
            assert!(backend.delete_record("note", "id").is_err());
            server.join().map_err(|_| anyhow::anyhow!("test server panicked"))??;
        }
        Ok(())
    }

    #[test]
    fn test_record_crud_plugin() -> Result<()> {
        let url = serve("record-test");
        let backend = PluginBackend::connect(&url, Some("record-test"))?;
        crate::memory::backends::tests::record_conformance(&backend)?;
        assert!(answer(&RamBackend::default(), "store.record", &json!({ "kind": "note" })).is_err());
        assert!(answer(&RamBackend::default(), "store.delete_record", &json!({ "id": "missing" })).is_err());
        Ok(())
    }

    #[test]
    fn test_plugin_store_conformance() {
        let url = serve("secret-token");
        let store = Generic::new(PluginBackend::connect(&url, Some("secret-token")).unwrap());
        crate::memory::store::tests::conformance(&store);
        assert!(PluginBackend::connect(&url, Some("wrong")).is_err());
        crate::memory::embeddings::tests::lifecycle(&store);
        // A plugin that leaves search to the Engine answers null
        let query = crate::memory::embeddings::VectorQuery { sessions: vec!["c".into()], model: "m@1".into(), vector: vec![1.0], filter: Default::default(), min_score: 0.0, k: 3 };
        assert_eq!(store.vector_search(&query).unwrap(), None);
    }
}
