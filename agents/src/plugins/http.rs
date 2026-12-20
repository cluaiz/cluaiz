//! Trusted construction of the one request covered by an owner decision.
use anyhow::{bail, ensure, Result};
use serde_json::Value;
use std::collections::HashMap;
use url::Url;

pub fn protected(input: &Value) -> bool {
    input.get("connection").is_some() || matches!(input["method"].as_str(), Some("POST"|"PUT"|"PATCH"|"DELETE"))
}

pub(super) struct Approved {
    pub method: String,
    pub url: Url,
    pub headers: HashMap<String, String>,
    pub body: Option<String>,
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
    ensure!(input.get("connection").is_none(), "Connection requires scoped authentication");
    let map = input.as_object().ok_or_else(|| anyhow::anyhow!("Expected API input"))?;
    ensure!(map.keys().all(|k| matches!(k.as_str(),"url"|"method"|"query"|"headers"|"json"|"form"|"text"|"connection"|"timeout_ms"|"max_bytes")), "Unknown field");
    let method = match map.get("method") {
        None => "GET",
        Some(m) => m.as_str().ok_or_else(|| anyhow::anyhow!("Invalid method"))?,
    };
    let write = matches!(method, "POST"|"PUT"|"PATCH"|"DELETE");
    ensure!(write || matches!(method,"GET"|"HEAD"|"OPTIONS"), "Unsupported method");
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
    let limit = |name:&str,default,max| map.get(name).map_or(Some(default),Value::as_u64)
        .filter(|v| (1..=max).contains(v)).ok_or_else(|| anyhow::anyhow!("Invalid request limit"));
    Ok(Approved { method:method.into(),url,headers,body,max_bytes:limit("max_bytes",16384,65536)?,timeout_ms:limit("timeout_ms",10000,20000)? })
}

#[cfg(test)]
#[path="test_http_approval.rs"]
mod tests;
