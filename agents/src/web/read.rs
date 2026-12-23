//! Reads one page for keeping. The caller owns the copy and its `refresh` object: sent back, it lets
//! the website answer "not changed" instead of the page.
use super::{discovery::{self, Got}, error, limit, page, plain, sitemap, text, Counted, MAX_MOVES};
use serde_json::{json, Value};

const DEFAULT_CHARS: u64 = 50_000;
/// Within what a chat reads of a saved page (`workspace::source_text`, 256 KB)
const MOST_CHARS: u64 = 200_000;
const MOST_BYTES: u64 = 2 * 1024 * 1024;
const VALIDATORS: [(&str, &str); 2] = [("etag", "If-None-Match"), ("last_modified", "If-Modified-Since")];

fn valid(key: &str, value: &str) -> bool {
    if value.is_empty() || value.len() > 512 || value.contains("{{") || !value.bytes().all(|b| (32..127).contains(&b)) {
        return false;
    }
    if key == "etag" {
        let tag = value.strip_prefix("W/").unwrap_or(value);
        return tag.strip_prefix('"').and_then(|s| s.strip_suffix('"')).is_some_and(|s| !s.contains(['"', ' ']));
    }
    httpdate::parse_http_date(value).is_ok()
}

/// The conditional headers of a `refresh` object that belongs to this address and these options
fn conditions(previous: &Value, url: &str, view: &Value) -> Result<Value, Value> {
    let state = previous.as_object().ok_or_else(|| error("refresh must be an object"))?;
    if state.keys().any(|key| !matches!(key.as_str(), "url" | "view" | "etag" | "last_modified")) {
        return Err(error("Unknown refresh field"));
    }
    if !state.is_empty() && (previous["url"] != url || previous["view"] != *view) {
        return Err(error("Use the refresh object of this exact address, format and max_chars"));
    }
    let mut headers = json!({});
    for (key, name) in VALIDATORS {
        if let Some(raw) = state.get(key) {
            headers[name] = json!(raw.as_str().filter(|value| valid(key, value)).ok_or_else(|| error(format!("Invalid refresh {key}")))?);
        }
    }
    Ok(headers)
}

pub fn run(http: &mut Counted, args: &Value) -> Result<Value, Value> {
    let format = args.get("format").map_or(Some("markdown"), Value::as_str).filter(|f| matches!(*f, "markdown" | "text")).ok_or_else(|| error("format is markdown or text"))?;
    let most = limit(args, "max_chars", DEFAULT_CHARS, 1, MOST_CHARS)?;
    let mut url = discovery::typed(&args["url"])?;
    let view = json!([format, most]);
    let previous = args.get("refresh");
    let mut headers = previous.map_or(Ok(json!({})), |previous| conditions(previous, url.as_str(), &view))?;
    let mut robots = (url.origin(), discovery::rules(http, &url)?);
    let mut moves = 0;
    let answer = loop {
        if robots.0 != url.origin() {
            robots = (url.origin(), discovery::rules(http, &url)?);
        }
        if !sitemap::allowed(&robots.1, &url) {
            return Err(error("The website's robots.txt does not allow this address"));
        }
        match discovery::request(http, &url, &headers, MOST_BYTES)? {
            Got::Answer(answer) => break answer,
            Got::Moved(_) if moves == MAX_MOVES => return Err(error("The address is redirected too often")),
            // What is known of the old address says nothing about the new one
            Got::Moved(next) => (url, headers, moves) = (next, json!({}), moves + 1),
        }
    };
    let status = answer["status"].as_u64().unwrap_or(0);
    if status == 304 && headers != json!({}) {
        let previous = previous.unwrap_or(&Value::Null);
        if let (Some(old), Some(new)) = (previous["etag"].as_str(), answer["etag"].as_str()) {
            if !valid("etag", new) || old.trim_start_matches("W/") != new.trim_start_matches("W/") {
                return Err(error("The website says unchanged, but names another version"));
            }
        }
        return Ok(json!({ "status": "not_modified", "http_status": 304, "url": url.as_str(), "refresh": previous }));
    }
    if status != 200 {
        let mut problem = error(format!("The website answered with HTTP {status}"));
        problem["http_status"] = json!(status);
        let delay = answer["retry_after"].as_str().filter(|v| valid("date", v) || (v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u32>().is_ok()));
        if let Some(delay) = delay.filter(|_| matches!(status, 429 | 503)) {
            problem["retry_after"] = json!(delay);
        }
        return Err(problem);
    }
    let Some(body) = answer["body"].as_str().filter(|_| answer["truncated"] == false) else {
        return Err(error(format!("The page is larger than {} MB", MOST_BYTES / 1024 / 1024)));
    };
    let mut output = extract(&answer, body, format)?;
    let whole = output["content"].as_str().unwrap_or_default();
    let content: String = whole.chars().take(most as usize).collect();
    let truncated = content.len() < whole.len();
    // A cut page never replaces a whole copy
    if truncated && previous.is_some() {
        return Err(error(format!("The page is longer than {most} characters")));
    }
    let mut refresh = json!({ "url": url.as_str(), "view": view });
    for (key, _) in VALIDATORS {
        if let Some(value) = answer[key].as_str().filter(|value| valid(key, value)) {
            refresh[key] = json!(value);
        }
    }
    output["content"] = json!(content);
    for (key, value) in [("status", json!("success")), ("http_status", json!(200)), ("url", json!(url.as_str())), ("format", json!(format)), ("truncated", json!(truncated)), ("refresh", refresh)] {
        output[key] = value;
    }
    Ok(output)
}

fn extract(answer: &Value, body: &str, format: &str) -> Result<Value, Value> {
    if page::is_html(answer) {
        let doc = page::parse(body)?;
        let about = page::details(&doc);
        return Ok(json!({ "title": about.title, "description": about.description, "noindex": about.noindex, "sign_in": about.sign_in, "content": text::of(&doc, format == "markdown") }));
    }
    let kind = answer["content_type"].as_str().unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if !(kind.starts_with("text/") || kind.contains("json") || kind.contains("xml")) {
        return Err(error(format!("This address is not a text page ({kind})")));
    }
    let content = if format == "markdown" { plain::markdown(&kind, body) } else { body.to_owned() };
    Ok(json!({ "title": "", "description": "", "noindex": false, "sign_in": false, "content": content }))
}
