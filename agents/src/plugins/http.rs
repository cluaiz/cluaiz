//! Trusted construction of the one request covered by an owner decision.
use anyhow::{bail, ensure, Result};
use serde_json::Value;
use std::collections::HashMap;
use url::Url;
#[path="connection.rs"]
pub mod connection;
#[path="upload.rs"]
mod upload;
#[path="http_call.rs"]
mod call;
pub use call::call;

pub fn needs_project(input: &Value) -> bool {
    given(input, "connection").is_some() || given(input, "file").is_some()
}

/// A field with a value: models often send an unused one as null
fn given<'a>(input: &'a Value, name: &str) -> Option<&'a Value> {
    input.get(name).filter(|value| !value.is_null())
}

pub fn protected(input: &Value) -> bool {
    needs_project(input) || matches!(input["method"].as_str(), Some("POST"|"PUT"|"PATCH"|"DELETE"))
}

pub(super) struct Approved {
    pub method: String,
    pub url: Url,
    pub headers: HashMap<String, String>,
    pub private_query: Option<String>,
    pub body: Option<String>,
    pub upload: Option<Vec<u8>>,
    pub max_bytes: u64,
    pub timeout_ms: u64,
}

fn pairs(value: &Value) -> Result<Vec<(&str, &str)>> {
    let rows = value.as_array().filter(|a| a.len() <= 64).ok_or_else(|| anyhow::anyhow!("Expected up to 64 pairs"))?;
    rows.iter().map(|r| {
        ensure!(r.as_array().is_some_and(|a| a.len()==2), "Expected [name, value]");
        let (Some(k), Some(v)) = (r[0].as_str(),r[1].as_str()) else { bail!("Use string pairs") };
        ensure!(!k.is_empty(), "Missing field name");
        Ok((k,v))
    }).collect()
}

pub(super) fn prepare(input: &Value) -> Result<Approved> {
    if let Some(name) = given(input, "connection") {
        ensure!(connection::valid_reference(name.as_str().unwrap_or_default()), "Invalid connection reference");
    }
    let map = input.as_object().ok_or_else(|| anyhow::anyhow!("Expected API input"))?;
    ensure!(map.keys().all(|k| matches!(k.as_str(),"url"|"method"|"query"|"headers"|"json"|"form"|"text"|"connection"|"timeout_ms"|"max_bytes"|"pagination"|"file")), "Unknown field");
    let method = match map.get("method") {
        None => "GET",
        Some(m) => m.as_str().ok_or_else(|| anyhow::anyhow!("Invalid method"))?,
    };
    let write = matches!(method, "POST"|"PUT"|"PATCH"|"DELETE");
    ensure!(write || matches!(method,"GET"|"HEAD"|"OPTIONS"), "Unsupported method");
    if let Some(p) = input.get("pagination") {
        let p = p.as_object().ok_or_else(|| anyhow::anyhow!("Invalid pagination"))?;
        ensure!(method=="GET" && given(input, "connection").is_none()
            && p.keys().all(|k| matches!(k.as_str(),"parameter"|"first"|"pages")), "Public GET pagination only");
        let field = p.get("parameter").and_then(Value::as_str).unwrap_or("");
        let first = p.get("first").and_then(Value::as_u64);
        let count = p.get("pages").and_then(Value::as_u64).filter(|n| (1..=8).contains(n));
        ensure!(!field.is_empty() && field.len()<=64 && first.zip(count).is_some_and(|(f,n)| f.checked_add(n).is_some()),
            "Invalid page range");
    }
    let raw = input["url"].as_str().unwrap_or("");
    let mut url = Url::parse(raw).map_err(|_| anyhow::anyhow!("Invalid API endpoint"))?;
    ensure!(url.scheme()=="https" && url.username().is_empty() && url.password().is_none()
        && url.fragment().is_none() && !raw.contains("{{"), "Expected HTTPS without credentials or templates");
    if let Some(query) = map.get("query") {
        for (k,v) in pairs(query)? { url.query_pairs_mut().append_pair(k,v); }
    }
    ensure!(url.as_str().len()<=4096 && !url.query_pairs().any(|(k,_)| matches!(
        k.to_ascii_lowercase().replace('-', "_").as_str(), "key"|"api_key"|"apikey"|"token"|"access_token"|"password"|"authorization"|"secret"|"signature"
    )), "Omit credentials and keep URLs within 4096 bytes");
    let mut headers = HashMap::new();
    if let Some(h) = map.get("headers") {
        for (key,value) in h.as_object().ok_or_else(|| anyhow::anyhow!("Expected headers object"))? {
            let key = key.to_ascii_lowercase();
            ensure!(matches!(key.as_str(),"accept"|"accept-language"|"if-match"|"if-none-match"|"if-modified-since"|"idempotency-key")
                && !headers.contains_key(&key), "Unsupported or duplicate header");
            let v = value.as_str().unwrap_or("");
            ensure!(!v.is_empty() && v.len()<=512 && !v.contains("{{") && v.bytes().all(|b| (32..127).contains(&b)), "Invalid header");
            headers.insert(key,v.to_owned());
        }
    }
    let mut body = None;
    for kind in ["json","text","form"] {
        let Some(value)=map.get(kind) else { continue };
        ensure!(write && body.is_none(),"Use at most one body on a write");
        let (mime,data) = match kind {
            "json" => ("application/json", value.to_string()),
            "form" => ("application/x-www-form-urlencoded", url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs(value)?).finish()),
            _ => ("text/plain; charset=utf-8",value.as_str().ok_or_else(|| anyhow::anyhow!("Expected text"))?.to_owned()),
        };
        ensure!(data.len()<=65536,"Body exceeds 64 KiB");
        headers.insert("content-type".to_owned(),mime.to_owned());
        body=Some(data);
    }
    if let Some(file)=given(input, "file") {
        ensure!(write && body.is_none(),"Use one body on a write");
        upload::label(file)?;
    }
    let limit = |name:&str,default,max| map.get(name).map_or(Some(default),Value::as_u64)
        .filter(|v| (1..=max).contains(v)).ok_or_else(|| anyhow::anyhow!("Invalid request limit"));
    Ok(Approved { method:method.into(),url,headers,private_query:None,body,upload:None,max_bytes:limit("max_bytes",16384,65536)?,timeout_ms:limit("timeout_ms",10000,20000)? })
}

pub(super) fn grant(input: &Value, scope: Option<&connection::Scope>) -> Result<Approved> {
    let mut request = prepare(input)?;
    if let Some(file)=given(input, "file") {
        ensure!(scope.is_some_and(|s|file["project_id"]==s.id.as_str()),"Wrong upload project");
    }
    if let Some(name) = input["connection"].as_str() {
        let config = cluaiz_core::EnvironmentManager::current().config_dir();
        scope.ok_or_else(|| anyhow::anyhow!("No trusted project"))?.apply(&config,name,&mut request)?;
    }
    Ok(request)
}

pub fn check(input: &Value, scope: Option<&connection::Scope>) -> Result<()> {
    grant(input,scope).map(drop)
}

/// Only trusted dispatchers call this after their exact call approval succeeds.
/// No user-supplied permission flag or HTTP transport arguments cross the WASM boundary.
pub async fn execute_scoped(input: Value, scope: Option<connection::Scope>) -> Result<String> {
    let scope = scope.map(|scope| scope.refreshed()).transpose()?;
    check(&input,scope.as_ref())?;
    ensure!(protected(&input), "Expected a protected HTTP request");
    let entry = crate::ToolsEngine::get_tool("http-request")?
        .filter(|t| t.enabled && t.is_wasm_plugin() && t.category == "plugin")
        .ok_or_else(|| anyhow::anyhow!("Enable the HTTP Request WASM plugin"))?;
    tokio::task::spawn_blocking(move || {
        let scope = scope.map(|scope| scope.refreshed()).transpose()?;
        let mut grant = grant(&input,scope.as_ref())?;
        let dir = crate::ToolsEngine::resolve_component_dir("plugin", "http-request")
            .ok_or_else(|| anyhow::anyhow!("Missing HTTP Request plugin"))?.canonicalize()?;
        ensure!(dir == std::path::Path::new(&entry.local_dir).canonicalize()?, "HTTP plugin location changed");
        let manifest:Value=serde_json::from_slice(&std::fs::read(dir.join("package.json"))?)?;
        ensure!(manifest["id"]=="http-request" && manifest["build_type"]=="wasm","Invalid HTTP plugin");
        let config=cluaiz_core::EnvironmentManager::current().config_dir();
        let mut net=super::net::NetAccess::for_plugin("http-request",&manifest,&config);
        if let Some(file)=given(&input, "file") {
            let permissions=crate::permissions::effective(&config,"plugin","http-request",&manifest);
            ensure!(["files","network"].iter().all(|kind|permissions.iter().any(|p|p.kind==*kind && p.on)),
                "Enable file and network permissions for uploads");
            upload::attach(scope.as_ref().ok_or_else(||anyhow::anyhow!("Missing project"))?,file,&mut grant)?;
        }
        net.authorize(grant);
        let mut binaries=std::fs::read_dir(&dir)?.flatten().map(|e|e.path())
            .filter(|p| p.extension().is_some_and(|e|e=="wasm"));
        let path=binaries.next().ok_or_else(|| anyhow::anyhow!("Missing HTTP WASM"))?.canonicalize()?;
        ensure!(binaries.next().is_none() && path.parent()==Some(dir.as_path()),"Ambiguous HTTP WASM");
        let envelope=serde_json::json!({"operation":"spend_approval","method":input["method"]});
        let memory = manifest["limits"]["memory_mb"].as_u64();
        let bytes=super::wasm::run_file(&path, &serde_json::to_vec(&envelope)?,memory,net)?;
        Ok(String::from_utf8(bytes)?)
    }).await?
}

/// Show simple record IDs. Distinguish other inputs without printing arbitrary fields.
pub fn description(input:&Value) -> Result<String> {
    let r=prepare(input)?;
    use sha2::{Digest, Sha256};
    let mut target = format!("{} {}{}", r.method, r.url.origin().ascii_serialization(), r.url.path());
    if let Some(name) = input["connection"].as_str() { target.push_str(&format!(" via {name}")); }
    for (key, value) in r.url.query_pairs() {
        if matches!(key.as_ref(), "id" | "item_id" | "order_id" | "record_id")
            && value.len() <= 64 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            target.push_str(&format!(" {key}={value}"));
        }
    }
    let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(input)?));
    let payload=match given(input, "file") {
        Some(file)=>upload::label(file)?,
        None=>format!("{} bytes",r.body.as_ref().map_or(0,String::len)),
    };
    Ok(format!("{target} ({payload}, request {})",&digest[..16]))
}

#[cfg(test)]
#[path="test_http_approval.rs"]
mod tests;
