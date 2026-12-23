//! Checked addresses, single requests and the links of a page.
use super::{error, page, Http, MAX_MOVES};
use scraper::{Html, Selector};
use serde_json::{json, Value};
use std::collections::HashSet;
use url::Url;

/// Most bytes read of a page while finding pages
const CRAWL_BYTES: u64 = 512 * 1024;

pub fn seed(value: &Value) -> Result<Url, Value> {
    let mut url = Url::parse(value.as_str().unwrap_or("")).map_err(|_| error("Use an absolute HTTPS address"))?;
    url.set_fragment(None);
    if !valid(&url) {
        return Err(error("Expected an HTTPS address without credentials, up to 2048 bytes"));
    }
    Ok(url)
}

fn valid(url: &Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
        && url.as_str().len() <= 2048 && !url.as_str().contains("{{")
}

/// The address a person typed: a bare domain gets https, and plain http is tried over https, the
/// only way `plugins::net` allows
pub fn typed(value: &Value) -> Result<Url, Value> {
    let text = value.as_str().unwrap_or("").trim();
    let rest = text.strip_prefix("http://").unwrap_or(text);
    seed(&json!(if rest.contains("://") { rest.to_owned() } else { format!("https://{rest}") }))
}

/// What one address answered
pub enum Got {
    Answer(Value),
    /// It sent the reader on to this address, which was not asked yet
    Moved(Url),
}

pub fn request(http: &mut dyn Http, url: &Url, headers: &Value, max_bytes: u64) -> Result<Got, Value> {
    let answer = http.fetch(&json!({ "url": url.as_str(), "headers": headers, "max_bytes": max_bytes, "method": "GET_NO_REDIRECT" }));
    if let Some(message) = answer["error"].as_str() {
        return Err(error(message));
    }
    if answer["final_url"].as_str() != Some(url.as_str()) {
        return Err(error("The answer is of another address"));
    }
    match answer["location"].as_str() {
        Some(_) => typed(&answer["location"]).map(Got::Moved).map_err(|_| error("The address moved to one that cannot be read")),
        None => Ok(Got::Answer(answer)),
    }
}

/// The robots.txt text of a page's origin. Anything but rules or a missing file stops the reader
pub fn rules(http: &mut dyn Http, page: &Url) -> Result<String, Value> {
    let mut url = page.join("/robots.txt").map_err(|_| error("Invalid robots.txt address"))?;
    for _ in 0..=MAX_MOVES {
        let answer = match request(http, &url, &json!({}), CRAWL_BYTES)? {
            Got::Moved(next) => { url = next; continue }
            Got::Answer(answer) => answer,
        };
        return match answer["status"].as_u64() {
            Some(404 | 410) => Ok(String::new()),
            Some(200) if answer["truncated"] == false => {
                let body = answer["body"].as_str().ok_or_else(|| error("robots.txt has no text"))?;
                if body.trim_start().starts_with('<') {
                    return Err(error("robots.txt of this website is a web page, not rules. Nothing was read."));
                }
                Ok(body.to_owned())
            }
            _ => Err(error("Could not confirm the robots.txt rules of this website. Nothing was read.")),
        };
    }
    Err(error("robots.txt is redirected too often"))
}

/// An answer that is a page with a good status, else what is wrong with it
pub fn page(answer: Value) -> Result<Value, Value> {
    let status = answer["status"].as_u64().unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(json!({ "status": "error", "http_status": status, "message": format!("The website answered with HTTP {status}") }));
    }
    if !page::is_html(&answer) {
        return Err(error("This address is not a web page"));
    }
    Ok(answer)
}

pub fn fetch(http: &mut dyn Http, url: &Url) -> Result<Got, Value> {
    Ok(match request(http, url, &json!({}), CRAWL_BYTES)? {
        Got::Answer(answer) => Got::Answer(page(answer)?),
        moved => moved,
    })
}

/// The distinct addresses a page links to that `allow` accepts, and whether some were left out
pub fn links(url: &Url, doc: &Html, allow: impl Fn(&Url) -> bool) -> Result<(Vec<Url>, bool), Value> {
    let css = |text| Selector::parse(text).map_err(|_| error("Link selector failed"));
    let base = doc.select(&css("base[href]")?).next()
        .and_then(|e| url.join(e.attr("href")?).ok()).unwrap_or_else(|| url.clone());
    let mut seen = HashSet::from([url.clone()]);
    let mut found = Vec::new();
    let mut remaining = 24000;
    for node in doc.select(&css("a[href], area[href]")?) {
        let Some(raw) = node.attr("href") else { continue };
        if raw.len() > 2048 || raw.trim().is_empty() { continue; }
        let Ok(mut target) = base.join(raw) else { continue };
        target.set_fragment(None);
        if !valid(&target) || !allow(&target) || !seen.insert(target.clone()) { continue; }
        let size = target.as_str().len();
        if found.len() >= 100 || size > remaining { return Ok((found, true)); }
        remaining -= size;
        found.push(target);
    }
    Ok((found, false))
}
