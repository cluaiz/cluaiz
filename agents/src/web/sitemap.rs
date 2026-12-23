//! robots.txt matching, and the pages a sitemap or an index of at most three sitemaps lists.
use super::{discovery::{self, Got}, error, paths::Paths, Http};
use serde_json::{json, Value};
use std::collections::HashSet;
use url::Url;

pub fn allowed(robots: &str, url: &Url) -> bool {
    robotstxt::DefaultMatcher::default().one_agent_allowed_by_robots(robots, "Cluaiz", url.as_str())
}

pub fn source(args: &Value, seed: &Url, depth: u64, paths: &Paths) -> Result<Option<Url>, Value> {
    let Some(raw) = args.get("sitemap_url") else { return Ok(None) };
    let map = discovery::seed(raw)?;
    if depth == 0 || map.origin() != seed.origin() || paths.excluded(&map) || map == *seed {
        return Err(error("Use a distinct same-origin sitemap at depth 1 or more outside excluded paths"));
    }
    Ok(Some(map))
}

fn read(http: &mut dyn Http, map: &Url, paths: &Paths, robots: &str) -> Result<(bool, Vec<Url>, bool), Value> {
    if paths.excluded(map) || !allowed(robots, map) { return Err(error("Sitemap path denied")); }
    let response = match discovery::request(http, map, &json!({}), 512 * 1024)? {
        Got::Answer(answer) => answer,
        Got::Moved(url) => return Err(error(format!("The sitemap moved to {url}. Use that address"))),
    };
    if response["status"] != 200 || response["truncated"] != false {
        return Err(error("Expected a complete sitemap with HTTP 200"));
    }
    let body = response["body"].as_str().unwrap_or("");
    if body.len() > 524288 { return Err(error("Sitemap exceeds 512 KiB")); }
    let options = roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 32000, ..Default::default() };
    let xml = roxmltree::Document::parse_with_options(body, options)
        .map_err(|_| error("Expected bounded sitemap XML without DTD"))?;
    let root = xml.root_element();
    let ns = root.tag_name().namespace();
    let (index, item) = match root.tag_name().name() {
        "urlset" => (false, "url"),
        "sitemapindex" => (true, "sitemap"),
        _ => return Err(error("Expected urlset or sitemapindex")),
    };
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for entry in root.children().filter(|n| n.is_element()) {
        if entry.tag_name().namespace() != ns || !entry.has_tag_name(item) { return Err(error("Invalid sitemap entry")); }
        let mut locs = entry.children().filter(|n| n.tag_name().namespace() == ns && n.has_tag_name("loc"));
        let loc = locs.next().ok_or_else(|| error("Missing sitemap location"))?;
        if locs.next().is_some() || loc.children().count() != 1 || !loc.first_child().is_some_and(|n| n.is_text()) {
            return Err(error("Expected one text location per entry"));
        }
        let url = discovery::seed(&json!(loc.text().unwrap_or("").trim()))?;
        if url.origin() != map.origin() || (!index && !paths.allows(&url)) || !seen.insert(url.clone()) { continue; }
        if urls.len() == if index { 3 } else { 128 } { return Ok((index, urls, true)); }
        urls.push(url);
    }
    Ok((index, urls, false))
}

pub fn discover(http: &mut dyn Http, map: &Url, paths: &Paths, robots: &str) -> Result<(Vec<Url>, Vec<Url>, bool), Value> {
    let (index, urls, mut cut) = read(http, map, paths, robots)?;
    let mut maps = vec![map.clone()];
    if !index { return Ok((urls, maps, cut)); }
    let mut pages = Vec::new();
    for child in urls {
        if child == *map { return Err(error("Recursive sitemap index")); }
        let (nested, entries, clipped) = read(http, &child, paths, robots)?;
        if nested { return Err(error("Nested sitemap index")); }
        pages.extend(entries);
        cut |= clipped;
        maps.push(child);
    }
    Ok((pages, maps, cut))
}
