//! An API call the Engine makes itself, with the input and the answer of the `http-request` plugin
//! and no plugin installed. The checks are the same ones: `prepare` and `grant` build the request,
//! `net.rs` sends it.
use super::{check, connection::Scope, given, grant, prepare, protected};
use crate::plugins::net::NetAccess;
use anyhow::{ensure, Result};
use serde_json::{json, Value};

/// Sends the request and returns `{status: "response", http_status, …}`, or the pages of a numbered
/// read. A [`protected`] input (a write, or any call with a saved key) must have its exact approval
/// already: only trusted dispatchers call this. Err is an input that is not allowed.
pub async fn call(input: Value, scope: Option<Scope>) -> Result<Value> {
    ensure!(given(&input, "file").is_none(), "File uploads need the HTTP Request plugin and its file permission");
    let scope = scope.map(|scope| scope.refreshed()).transpose()?;
    check(&input, scope.as_ref())?;
    tokio::task::spawn_blocking(move || {
        let mut net = NetAccess::for_api();
        if !protected(&input) {
            return public(&input, |request| net.fetch(request.to_string().as_bytes()));
        }
        // The project or its key may have changed while the user was deciding
        let scope = scope.map(|scope| scope.refreshed()).transpose()?;
        net.authorize(grant(&input, scope.as_ref())?);
        Ok(answer(&input, &net.fetch(json!({ "method": "APPROVED_HTTP", "url": "" }).to_string().as_bytes())))
    }).await?
}

/// A read without a key, of one address or of up to eight numbered pages
fn public(input: &Value, mut send: impl FnMut(&Value) -> Value) -> Result<Value> {
    let request = |input: &Value| -> Result<Value> {
        let read = prepare(input)?;
        let method = if read.method == "GET" { "GET_NO_REDIRECT" } else { &read.method };
        Ok(json!({ "method": method, "url": read.url.as_str(), "headers": read.headers, "max_bytes": read.max_bytes, "timeout_ms": read.timeout_ms }))
    };
    let pages = &input["pagination"];
    let (Some(parameter), Some(first), Some(count)) = (pages["parameter"].as_str(), pages["first"].as_u64(), pages["pages"].as_u64()) else {
        return Ok(answer(input, &send(&request(input)?)));
    };
    let twice = prepare(input)?.url.query_pairs().any(|(name, _)| name == parameter);
    ensure!(!twice, "The page parameter is in the address already");
    // All addresses are checked before the first is asked
    let requests = (first..first + count).map(|page| {
        let mut one = input.clone();
        if let Some(fields) = one.as_object_mut() { fields.remove("pagination"); }
        let mut query = one["query"].as_array().cloned().unwrap_or_default();
        query.push(json!([parameter, page.to_string()]));
        one["query"] = json!(query);
        Ok((page, request(&one)?))
    }).collect::<Result<Vec<_>>>()?;
    let mut replies = Vec::new();
    for (page, request) in requests {
        let reply = answer(input, &send(&request));
        let whole = reply["http_status"].as_u64().is_some_and(|status| (200..300).contains(&status)) && reply["truncated"] == false && reply.get("body_error").is_none();
        replies.push(json!({ "page": page, "response": reply }));
        if !whole {
            return Ok(json!({ "status": "partial", "pages": replies, "next_page": page }));
        }
    }
    Ok(json!({ "status": "success", "pages": replies, "next_page": first + count }))
}

/// What the caller gets of an answer. A cut body is never shown as a whole one
fn answer(input: &Value, reply: &Value) -> Value {
    let Some(status) = reply["status"].as_u64() else {
        return json!({ "status": "error", "code": reply["code"], "message": reply["error"] });
    };
    let mime = reply["content_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let truncated = status == 206 || reply["truncated"] != false;
    let mut out = json!({ "status": "response", "http_status": status, "content_type": mime, "truncated": truncated, "headers": {} });
    for key in ["etag", "last_modified", "retry_after", "allow"] {
        if let Some(value) = reply[key].as_str() { out["headers"][key] = json!(value); }
    }
    if input["method"] == "HEAD" || matches!(status, 204 | 205 | 304) {
        return out;
    }
    let body = reply["body"].as_str().unwrap_or("");
    let is_json = mime == "application/json" || mime.ends_with("+json");
    if truncated {
        // Under a name of its own, so that nobody takes it for the whole. A character cut in two is left out
        if is_json || mime.starts_with("text/") {
            out["beginning"] = json!(body.trim_end_matches('\u{fffd}'));
            out["note"] = json!("Only the beginning of the answer. For more, ask for less at once (a filter, a page) or set a higher max_bytes");
        }
        return out;
    }
    if is_json {
        match serde_json::from_str::<Value>(body) {
            Ok(value) => out["json"] = value,
            Err(_) => out["body_error"] = json!("invalid_json"),
        }
    } else if mime.starts_with("text/") {
        out["text"] = json!(body);
    } else if !body.is_empty() {
        out["body_error"] = json!("unsupported_content_type");
    }
    out
}

#[cfg(test)]
#[path = "test_http_call.rs"]
mod tests;
