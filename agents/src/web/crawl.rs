//! Finds a website's pages: from a start address through its links and its sitemap, a bounded number
//! per call. What is left is returned as `continuation`, which the caller sends back to go on.
use super::{discovery::{self, Got}, error, frontier, limit, origins::Origins, page, paths::Paths, sitemap, text, Counted, MAX_MOVES, MAX_REQUESTS};
use serde_json::{json, Value};
use std::collections::HashMap;
use url::Url;

/// Most addresses one crawl knows, read and waiting together
const MAX_KNOWN: usize = 128;

pub fn run(http: &mut Counted, args: &Value) -> Result<Value, Value> {
    let mut start = discovery::typed(&args["url"])?;
    for _ in 0..=MAX_MOVES {
        match walk(http, args, &start)? {
            Got::Answer(mut answer) => {
                answer["url"] = json!(start.as_str());
                answer["requests"] = json!(http.asked);
                return Ok(answer);
            }
            Got::Moved(url) if args.get("sitemap_url").is_some() && url.origin() != start.origin() => {
                return Err(error(format!("The website moved to {url}. Start there, with its sitemap")));
            }
            Got::Moved(url) => start = url,
        }
    }
    Err(error("The address is redirected too often"))
}

/// The row of one page with where it is and which page led to it
fn placed(mut row: Value, url: &Url, level: u64, parent: &Option<String>) -> Value {
    for (key, value) in [("url", json!(url.as_str())), ("depth", json!(level)), ("parent", json!(parent))] {
        row[key] = value;
    }
    row
}

/// One call's part of the crawl, or where the start address sends its readers
fn walk(http: &mut Counted, args: &Value, seed: &Url) -> Result<Got, Value> {
    let origins = Origins::parse(args, seed)?;
    let depth = limit(args, "depth", 1, 0, 10)?;
    let pages = limit(args, "max_pages", 4, 1, 15)?;
    let chars = limit(args, "max_chars", 1000, 1, 3000)?;
    let paths = Paths::parse(args, seed)?;
    let map = sitemap::source(args, seed, depth, &paths)?;
    let resumed = args.get("continuation");
    // What a continuation is bound to: the same options must come with it
    let scope = json!([args["include_paths"], args["exclude_paths"], map.as_ref().map(Url::as_str), origins.names()]);
    let (mut seen, mut queue) = frontier::restore_in(seed, depth, resumed, |u| origins.allows(u))?;
    if resumed.is_some_and(|state| state["scope"] != scope) || queue.iter().any(|(url, level, _)| *level > 0 && !paths.allows(url)) {
        return Err(error("The continuation does not match the crawl's paths, sitemap or origins"));
    }
    let mut maps = match (&map, resumed) {
        (Some(url), Some(state)) => frontier::maps(state, seed, url, &seen)?,
        _ => Vec::new(),
    };
    let robots = discovery::rules(http, seed)?;
    let mut robots_by_origin = HashMap::from([(seed.origin().ascii_serialization(), robots.clone())]);
    let (mut results, mut blocked, mut partial, mut failed, mut sitemap_requests) = (Vec::new(), 0, false, 0, 0);
    if let Some(url) = map.filter(|_| resumed.is_none()) {
        if !sitemap::allowed(&robots, seed) { return Err(error("The website's robots.txt does not allow this address")); }
        let (urls, sources, cut) = sitemap::discover(http, &url, &paths, &robots)?;
        maps = sources;
        if maps.contains(seed) { return Err(error("The start address is a sitemap")); }
        sitemap_requests = maps.len();
        partial |= cut;
        for target in urls {
            if maps.contains(&target) || seen.contains(&target) { continue; }
            if seen.len() >= MAX_KNOWN { partial = true; break; }
            seen.insert(target.clone());
            queue.push_back((target, 1, Some(seed.to_string())));
        }
    }
    let sitemap_truncated = partial;
    while results.len() < pages as usize && http.asked < MAX_REQUESTS {
        let Some((url, level, parent)) = queue.pop_front() else { break };
        let origin = url.origin().ascii_serialization();
        if !robots_by_origin.contains_key(&origin) {
            let policy = (http.asked + 2 <= MAX_REQUESTS).then(|| discovery::rules(http, &url));
            match policy.filter(|_| http.asked < MAX_REQUESTS) {
                // No request is left for the page itself: the next call goes on here
                None => { queue.push_front((url, level, parent)); break; }
                Some(Ok(policy)) => { robots_by_origin.insert(origin.clone(), policy); }
                Some(Err(problem)) => { failed += 1; results.push(placed(problem, &url, level, &parent)); continue; }
            }
        }
        if !sitemap::allowed(robots_by_origin.get(&origin).map_or("", String::as_str), &url) {
            if level == 0 { return Err(error("The website's robots.txt does not allow this address")); }
            blocked += 1;
            continue;
        }
        let known = |target: &Url| origins.allows(target) && paths.allows(target) && !maps.contains(target);
        let read = match discovery::fetch(http, &url) {
            Ok(Got::Moved(target)) if level == 0 => return Ok(Got::Moved(target)),
            // Another page of this website: it takes this one's place, unless it is known already
            Ok(Got::Moved(target)) if known(&target) => {
                if seen.contains(&target) { continue; }
                if seen.len() < MAX_KNOWN {
                    seen.insert(target.clone());
                    queue.push_front((target, level, parent));
                    continue;
                }
                partial = true;
                Err(error(format!("Moved to {target}")))
            }
            Ok(Got::Moved(target)) => Err(error(format!("Moved to {target}, outside this crawl"))),
            Ok(Got::Answer(answer)) => page::parse(answer["body"].as_str().unwrap_or("")).map(|doc| (doc, answer["truncated"].clone())),
            Err(problem) => Err(problem),
        };
        let row = match read {
            Err(problem) => { failed += 1; problem }
            Ok((doc, source_truncated)) => {
                let mut clipped = false;
                if level < depth {
                    let (links, cut) = discovery::links(&url, &doc, known)?;
                    clipped = cut;
                    for target in links {
                        if seen.contains(&target) { continue; }
                        if seen.len() >= MAX_KNOWN { clipped = true; break; }
                        seen.insert(target.clone());
                        queue.push_back((target, level + 1, Some(url.to_string())));
                    }
                }
                let (words, about) = (text::of(&doc, false), page::details(&doc));
                let snippet: String = words.chars().take(chars as usize).collect();
                partial |= clipped || source_truncated == true;
                json!({"status":"success","title":about.title.chars().take(160).collect::<String>(),"content":snippet,
                    "noindex":about.noindex,"sign_in":about.sign_in,"content_truncated":snippet.len() < words.len(),
                    "links_truncated":clipped,"source_truncated":source_truncated})
            }
        };
        results.push(placed(row, &url, level, &parent));
    }
    let pending = queue.len();
    let mut continuation = frontier::save(seed, depth, seen, queue);
    if pending > 0 {
        continuation["scope"] = scope;
        continuation["maps"] = json!(maps.iter().map(Url::as_str).collect::<Vec<_>>());
    }
    let status = if failed > 0 && failed == results.len() { "error" } else if failed > 0 || partial || pending > 0 { "partial" } else { "success" };
    Ok(Got::Answer(json!({"status":status,"sitemap_requests":sitemap_requests,"sitemap_truncated":sitemap_truncated,
        "pages":results,"failed":failed,"blocked":blocked,"pending":pending,"continuation":continuation})))
}
