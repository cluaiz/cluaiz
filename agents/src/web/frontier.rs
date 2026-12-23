//! The pages still to read, kept by the caller between calls. Every address is checked again on receipt.
use super::{discovery, error};
use serde_json::{json,Value};
use std::collections::{HashSet,VecDeque};
use url::Url;

type Queue = VecDeque<(Url,u64,Option<String>)>;

pub fn restore_in(seed:&Url, depth:u64, state:Option<&Value>, allows:impl Fn(&Url)->bool) -> Result<(HashSet<Url>,Queue),Value> {
    let Some(state) = state else {
        return Ok((HashSet::from([seed.clone()]),VecDeque::from([(seed.clone(),0,None)])));
    };
    let invalid = || error("Invalid crawl continuation for this seed and depth");
    if state["seed"] != seed.as_str() || state["depth"] != depth { return Err(invalid()); }
    let visited = state["visited"].as_array().ok_or_else(invalid)?;
    let pending = state["pending"].as_array().ok_or_else(invalid)?;
    if pending.is_empty() || visited.len()+pending.len()>128 { return Err(invalid()); }
    let mut seen=HashSet::new();
    for value in visited {
        let url=discovery::seed(value)?;
        if !allows(&url) || !seen.insert(url) { return Err(invalid()); }
    }
    if !seen.contains(seed) { return Err(invalid()); }
    let mut queue=Queue::new();
    let mut last=0;
    for item in pending {
        let url=discovery::seed(&item["url"])?;
        let parent=discovery::seed(&item["parent"])?;
        let level=item["depth"].as_u64().ok_or_else(invalid)?;
        if !allows(&url) || level==0 || level<last || level>depth ||
            !visited.iter().any(|v| v==parent.as_str()) || !seen.insert(url.clone()) {
            return Err(invalid());
        }
        last=level;
        queue.push_back((url,level,Some(parent.to_string())));
    }
    Ok((seen,queue))
}

pub fn save(seed:&Url, depth:u64, mut seen:HashSet<Url>, queue:Queue) -> Value {
    if queue.is_empty() { return Value::Null; }
    let pending:Vec<_>=queue.into_iter().map(|(url,level,parent)| {
        seen.remove(&url);
        json!({"url":url.as_str(),"depth":level,"parent":parent})
    }).collect();
    let mut visited:Vec<_>=seen.iter().map(Url::as_str).collect();
    visited.sort_unstable();
    json!({"seed":seed.as_str(),"depth":depth,"visited":visited,"pending":pending})
}

/// The sitemaps a continued crawl has read, which it never reads as pages
pub fn maps(state: &Value, seed: &Url, first: &Url, seen: &HashSet<Url>) -> Result<Vec<Url>, Value> {
    let invalid = || error("Invalid sitemap history");
    let raw = state["maps"].as_array().filter(|v| v.len() <= 4).ok_or_else(invalid)?;
    let maps = raw.iter().map(discovery::seed).collect::<Result<Vec<_>, _>>()?;
    if maps.first() != Some(first) || maps.iter().any(|m| m.origin() != seed.origin() || seen.contains(m)) {
        return Err(invalid());
    }
    Ok(maps)
}
