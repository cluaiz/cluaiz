//! Reading websites, built into the Engine: finding the pages of a site ([`crawl`]) and reading one
//! page as Markdown or text ([`read`]). No plugin is involved. Every request goes through
//! `plugins::net`, and what a website answers is data: nothing here acts on it.

use serde_json::{json, Value};

use crate::plugins::net::NetAccess;

mod crawl;
mod discovery;
mod frontier;
mod origins;
mod page;
mod paths;
mod plain;
mod read;
mod sitemap;
mod text;
mod writer;

/// Requests one call may make, the limit of `plugins::net`
pub(crate) const MAX_REQUESTS: u32 = crate::plugins::net::MAX_REQUESTS;
/// Redirects followed for one address; each destination is checked and asks its own robots.txt
const MAX_MOVES: u32 = 5;

/// One request, `{url, method, headers?, max_bytes}`, and its answer as `plugins::net` gives it
trait Http {
    fn fetch(&mut self, request: &Value) -> Value;
}

impl Http for NetAccess {
    fn fetch(&mut self, request: &Value) -> Value {
        NetAccess::fetch(self, request.to_string().as_bytes())
    }
}

/// Counts the requests, so a call stops before the limit and its caller knows if any was made
struct Counted<'a> {
    http: &'a mut dyn Http,
    asked: u32,
}

impl Http for Counted<'_> {
    fn fetch(&mut self, request: &Value) -> Value {
        self.asked += 1;
        self.http.fetch(request)
    }
}

fn error(message: impl Into<String>) -> Value {
    json!({ "status": "error", "message": message.into() })
}

/// A number of the input within its limits, or its default
fn limit(args: &Value, name: &str, default: u64, min: u64, max: u64) -> Result<u64, Value> {
    let Some(raw) = args.get(name) else { return Ok(default) };
    raw.as_u64().filter(|n| (min..=max).contains(n))
        .ok_or_else(|| error(format!("{name} must be an integer from {min} to {max}")))
}

/// Runs `work`. Err is wrong input, found before any request; what a website did wrong is an
/// answer with `status: "error"`
fn answer(http: &mut dyn Http, work: impl FnOnce(&mut Counted) -> Result<Value, Value>) -> Result<Value, String> {
    let mut http = Counted { http, asked: 0 };
    match work(&mut http) {
        Err(problem) if http.asked == 0 => Err(problem["message"].as_str().unwrap_or("Invalid input").to_owned()),
        Ok(answer) | Err(answer) => Ok(answer),
    }
}

/// Finds and reads a bounded number of a website's pages. Blocks: call it on a blocking thread
pub fn crawl(args: &Value) -> Result<Value, String> {
    answer(&mut NetAccess::for_reader(), |http| crawl::run(http, args))
}

/// Reads one page, or learns that it did not change. Blocks: call it on a blocking thread
pub fn read(args: &Value) -> Result<Value, String> {
    answer(&mut NetAccess::for_reader(), |http| read::run(http, args))
}

#[cfg(test)]
mod test_crawl;
#[cfg(test)]
mod test_moves;
#[cfg(test)]
mod test_page;
#[cfg(test)]
mod test_read;
#[cfg(test)]
mod test_site;
#[cfg(test)]
mod test_sitemap;
