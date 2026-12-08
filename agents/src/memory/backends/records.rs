//! Two-way records over the existing configured stores and their outboxes.
use super::config::{self, Resolved, StorageConfig};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct Record { id: String, org_id: String, body: String }

static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Whether default-scoped owners should use their existing local files.
pub fn default_files_primary() -> Result<bool> {
    Ok(StorageConfig::load()?.resolve("", None).primary == config::FILES)
}

pub fn files_primary(kind: &str, id: &str) -> Result<bool> { Ok(rule(&StorageConfig::load()?, kind, id).primary == config::FILES) }

fn rule(config: &StorageConfig, kind: &str, id: &str) -> Resolved {
    let first = id.split('/').next().unwrap_or_default();
    match kind {
        "agent" => config.resolve(first, config::route_of(first).as_deref()),
        "project" => config.resolve("", Some(id)),
        "project_memory" | "automation" | "automation_run" => config.resolve("", Some(first)),
        _ => config.resolve("", None),
    }
}

fn check(kind: &str, id: &str) -> Result<()> {
    anyhow::ensure!(!kind.is_empty() && kind.len() <= 32 && kind.bytes().all(|c| c.is_ascii_lowercase() || c == b'_'), "Invalid record kind");
    anyhow::ensure!(!id.is_empty() && id.len() <= 255, "Record id must contain 1 to 255 bytes");
    Ok(())
}

fn destinations(config: &StorageConfig, kind: &str, id: &str, native: bool) -> Result<Vec<String>> {
    let resolved = rule(config, kind, id);
    let mut names = vec![resolved.primary];
    names.extend(resolved.replicas);
    if native && names.first().is_some_and(|name| name == config::FILES) { names.remove(0); }
    if !names.is_empty() { check(kind, id)?; }
    Ok(names)
}

/// Check record constraints before a native owner changes its file.
pub fn validate_native(kind: &str, id: &str) -> Result<()> { destinations(&StorageConfig::load()?, kind, id, true).map(|_| ()) }

/// Writes primary first, then the same value to replicas through their existing outboxes.
pub fn put(kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
    put_to(kind, id, org, body, false)
}

/// Native-file owners already persist their files primary; keep replica writes only there.
pub fn put_native(kind: &str, id: &str, org: &str, body: &str) -> Result<()> { put_to(kind, id, org, body, true) }

fn put_to(kind: &str, id: &str, org: &str, body: &str, native: bool) -> Result<()> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let config = StorageConfig::load()?;
    let destinations = destinations(&config, kind, id, native)?;
    let encoded = serde_json::to_string(&Record { id: id.into(), org_id: org.into(), body: body.into() })?;
    for name in destinations {
        config::record_store(&name)?.put_record(kind, id, org, &encoded)?;
    }
    Ok(())
}

/// Internal read; caller-facing owners must enforce organisation access before returning a body.
pub fn get(kind: &str, id: &str) -> Result<Option<String>> {
    check(kind, id)?;
    let config = StorageConfig::load()?;
    config::record_store(&rule(&config, kind, id).primary)?.record(kind, id)?
        .map(|body| Ok(serde_json::from_str::<Record>(&body)?.body)).transpose()
}

/// Lists current primaries only; stale rows left in an old primary are not returned.
fn entries(kind: &str, prefix: Option<&str>) -> Result<Vec<Record>> {
    check(kind, "list")?;
    let config = StorageConfig::load()?;
    let mut found = BTreeMap::new();
    let mut rules = vec![config.resolve("", None)];
    if let Some(prefix) = prefix { rules = vec![rule(&config, kind, prefix)]; }
    else if kind == "agent" { rules = config::all_rules(); }
    else if matches!(kind, "project" | "project_memory" | "automation" | "automation_run") {
        rules.extend(config.projects.keys().map(|project| config.resolve("", Some(project))));
    }
    for name in rules.into_iter().map(|rule| rule.primary).collect::<std::collections::BTreeSet<_>>() {
        for body in config::record_store(&name)?.records(kind)? {
            let record: Record = serde_json::from_str(&body).context("Invalid stored record envelope")?;
            if prefix.is_none_or(|prefix| record.id.starts_with(prefix)) && rule(&config, kind, &record.id).primary == name { found.insert(record.id.clone(), record); }
        }
    }
    Ok(found.into_values().collect())
}

pub fn list(kind: &str) -> Result<Vec<String>> { Ok(entries(kind, None)?.into_iter().map(|record| record.body).collect()) }

pub fn list_with_ids(kind: &str) -> Result<Vec<(String, String)>> { Ok(entries(kind, None)?.into_iter().map(|record| (record.id, record.body)).collect()) }

pub fn list_prefix_for_org(kind: &str, prefix: &str, org: &str) -> Result<Vec<(String, String)>> {
    Ok(entries(kind, Some(prefix))?.into_iter().filter(|record| record.org_id == org).map(|record| (record.id, record.body)).collect())
}

/// Organisation-scoped list for caller-facing owners; the unscoped list is for trusted copy jobs.
pub fn list_for_org(kind: &str, org: &str) -> Result<Vec<String>> {
    Ok(entries(kind, None)?.into_iter().filter(|record| record.org_id == org).map(|record| record.body).collect())
}

pub fn get_for_org(kind: &str, id: &str, org: &str) -> Result<Option<String>> {
    check(kind, id)?;
    let config = StorageConfig::load()?;
    let encoded = config::record_store(&rule(&config, kind, id).primary)?.record(kind, id)?;
    let record = encoded.map(|body| serde_json::from_str::<Record>(&body)).transpose()?;
    Ok(record.filter(|record| record.org_id == org).map(|record| record.body))
}

pub fn delete(kind: &str, id: &str) -> Result<()> {
    delete_from(kind, id, false)
}

pub fn delete_native(kind: &str, id: &str) -> Result<()> { delete_from(kind, id, true) }

fn delete_from(kind: &str, id: &str, native: bool) -> Result<()> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let config = StorageConfig::load()?;
    for name in destinations(&config, kind, id, native)? {
        config::record_store(&name)?.delete_record(kind, id)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "test_record_routing.rs"]
mod tests;
