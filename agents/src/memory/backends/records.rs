//! Two-way records over the existing configured stores and their outboxes.
use super::config::{self, Resolved, StorageConfig};
use crate::memory::unreadable;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct Record {
    id: String, org_id: String, body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native: Option<serde_json::Value>,
}

static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Record kinds owned by Engine features; session headers/events are copied separately.
pub const KINDS: &[&str] = &["user", "user_picture", "user_banner", "user_assistant", "org", "org_rules", "org_logo", "org_banner", "team", "activity", "note", "note_sequence", "agent", "project", "project_memory", "automation", "automation_run", "prompt"];

fn copy_row(kind: &str, body: &str) -> Result<(Record, serde_json::Value)> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|_| anyhow::anyhow!("Invalid {kind} record envelope"))?;
    anyhow::ensure!(value.is_object(), "Invalid {kind} record envelope");
    let record: Record = serde_json::from_value(value.clone()).map_err(|_| anyhow::anyhow!("Invalid {kind} record envelope"))?;
    check(kind, &record.id)?;
    Ok((record, value))
}

fn copy_rows(store: &dyn crate::memory::EventStore, kind: &str) -> Result<BTreeMap<String, serde_json::Value>> {
    let mut rows = BTreeMap::new();
    for encoded in store.records(kind)? {
        let (record, value) = copy_row(kind, &encoded)?;
        let stored = store.record(kind, &record.id)?.context("Record identity missing during copy")?;
        anyhow::ensure!(copy_row(kind, &stored)?.1 == value, "Record changed during copy: {kind}/{}", record.id);
        anyhow::ensure!(rows.insert(record.id, value).is_none(), "Duplicate {kind} record id");
    }
    Ok(rows)
}

/// Copies one kind of record envelope between backends, preserving opaque bodies and extra fields.
/// Requires no other source or target writers for the entire operation, including other processes
/// and direct backend calls. The caller must arrange that quiescence; this function does not.
/// Read-back checks detect some changes but do not make a distributed transaction or atomic max.
/// A failed verification returns an error; earlier target writes are not rolled back.
pub fn copy_kind(from: &dyn crate::memory::EventStore, to: &dyn crate::memory::EventStore, kind: &str) -> Result<usize> {
    check(kind, "copy")?;
    let before = copy_rows(from, kind)?;
    for (id, source) in &before {
        let record: Record = serde_json::from_value(source.clone())?;
        let mut expected = source.clone();
        if kind == "note_sequence" && id == "highest" {
            expected["body"] = serde_json::Value::String(merged_note_sequence(to, &record.body)?);
        }
        to.put_record(kind, id, &record.org_id, &serde_json::to_string(&expected)?)?;
        let copied = to.record(kind, id)?.context("Copied record missing from target")?;
        anyhow::ensure!(copy_row(kind, &copied)?.1 == expected, "Record copy verification failed: {kind}/{id}");
    }
    anyhow::ensure!(copy_rows(from, kind)? == before, "Source {kind} records changed during copy");
    Ok(before.len())
}

/// Every envelope of one kind as (id, organisation, body), checked as `copy_kind` checks them.
pub fn envelopes(from: &dyn crate::memory::EventStore, kind: &str) -> Result<Vec<(String, String, String)>> {
    copy_rows(from, kind)?.into_values().map(|value| {
        let record: Record = serde_json::from_value(value)?;
        Ok((record.id, record.org_id, record.body))
    }).collect()
}

fn merged_note_sequence(to: &dyn crate::memory::EventStore, source: &str) -> Result<String> {
    let source = source.parse::<u64>().context("Invalid source note sequence")?;
    let target = match to.record("note_sequence", "highest")? {
        Some(body) => {
            let (record, _) = copy_row("note_sequence", &body)?;
            anyhow::ensure!(record.id == "highest", "Target note sequence identity mismatch");
            record.body.parse::<u64>().context("Invalid target note sequence")?
        }
        None => 0,
    };
    Ok(source.max(target).to_string())
}

/// Writes one envelope straight to a store and reads it back; for offline copies from native files.
pub fn put_envelope(to: &dyn crate::memory::EventStore, kind: &str, id: &str, org: &str, body: &str) -> Result<()> {
    put_envelope_with_hint(to, kind, id, org, body, None)
}

pub(super) fn put_envelope_with_hint(
    to: &dyn crate::memory::EventStore, kind: &str, id: &str, org: &str, body: &str, native: Option<serde_json::Value>,
) -> Result<()> {
    check(kind, id)?;
    let body = if kind == "note_sequence" && id == "highest" {
        merged_note_sequence(to, body)?
    } else {
        body.into()
    };
    let encoded = serde_json::to_string(&Record { id: id.into(), org_id: org.into(), body, native })?;
    to.put_record(kind, id, org, &encoded)?;
    let copied = to.record(kind, id)?.context("Copied record missing from target")?;
    anyhow::ensure!(copy_row(kind, &copied)?.1 == serde_json::from_str::<serde_json::Value>(&encoded)?, "Record copy verification failed: {kind}/{id}");
    Ok(())
}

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

pub(crate) fn check(kind: &str, id: &str) -> Result<()> {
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
    put_to(kind, id, org, body, false, None)
}

/// Native-file owners already persist their files primary; keep replica writes only there.
pub fn put_native(kind: &str, id: &str, org: &str, body: &str) -> Result<()> { put_to(kind, id, org, body, true, None) }

/// Native owners may carry location intent outside their unchanged body; interpretation is theirs.
pub fn put_native_with_hint(kind: &str, id: &str, org: &str, body: &str, hint: serde_json::Value) -> Result<()> {
    put_to(kind, id, org, body, true, Some(hint))
}

fn put_to(kind: &str, id: &str, org: &str, body: &str, native: bool, hint: Option<serde_json::Value>) -> Result<()> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let config = StorageConfig::load()?;
    let destinations = destinations(&config, kind, id, native)?;
    let encoded = serde_json::to_string(&Record { id: id.into(), org_id: org.into(), body: body.into(), native: hint })?;
    for name in destinations {
        config::record_store(&name)?.put_record(kind, id, org, &encoded)?;
    }
    unreadable::forget(kind, id);
    Ok(())
}

/// That the envelope reads says nothing of the body in it, so a record named for its body stays named
fn envelope(kind: &str, id: &str, encoded: &str) -> Result<Record> {
    serde_json::from_str(encoded).map_err(|_| unreadable::name(kind, id))
}

/// Internal read; caller-facing owners must enforce organisation access before returning a body.
pub fn get(kind: &str, id: &str) -> Result<Option<String>> {
    check(kind, id)?;
    let config = StorageConfig::load()?;
    config::record_store(&rule(&config, kind, id).primary)?.record(kind, id)?
        .map(|body| Ok(envelope(kind, id, &body)?.body)).transpose()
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
            let Ok(record) = serde_json::from_str::<Record>(&body) else {
                let value: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
                unreadable::name(kind, value["id"].as_str().unwrap_or("?"));
                continue;
            };
            if prefix.is_none_or(|prefix| record.id.starts_with(prefix)) && rule(&config, kind, &record.id).primary == name { found.insert(record.id.clone(), record); }
        }
    }
    Ok(found.into_values().collect())
}

pub fn list(kind: &str) -> Result<Vec<String>> { Ok(entries(kind, None)?.into_iter().map(|record| record.body).collect()) }

pub fn list_with_ids(kind: &str) -> Result<Vec<(String, String)>> { Ok(entries(kind, None)?.into_iter().map(|record| (record.id, record.body)).collect()) }

pub fn list_prefix_for_org(kind: &str, prefix: &str, org: &str) -> Result<Vec<(String, String)>> {
    Ok(list_prefix_with_hint_for_org(kind, prefix, org)?.into_iter().map(|(id, body, _)| (id, body)).collect())
}

/// Organisation filtering happens before a caller interprets the owner's native hint.
pub fn list_prefix_with_hint_for_org(kind: &str, prefix: &str, org: &str) -> Result<Vec<(String, String, Option<serde_json::Value>)>> {
    Ok(entries(kind, Some(prefix))?.into_iter().filter(|record| record.org_id == org).map(|record| (record.id, record.body, record.native)).collect())
}

/// Organisation-scoped list for caller-facing owners; the unscoped list is for trusted copy jobs.
pub fn list_for_org(kind: &str, org: &str) -> Result<Vec<String>> {
    Ok(entries(kind, None)?.into_iter().filter(|record| record.org_id == org).map(|record| record.body).collect())
}

pub fn get_for_org(kind: &str, id: &str, org: &str) -> Result<Option<String>> {
    check(kind, id)?;
    let config = StorageConfig::load()?;
    let encoded = config::record_store(&rule(&config, kind, id).primary)?.record(kind, id)?;
    let record = encoded.map(|body| envelope(kind, id, &body)).transpose()?;
    Ok(record.filter(|record| record.org_id == org).map(|record| record.body))
}

/// Puts the records under `prefix` that are of organisation `from` into `to`, in the primary and in every
/// replica; how many. A store that cannot be read stops it, and calling it again goes on.
pub fn change_org(kind: &str, prefix: &str, from: &str, to: &str) -> Result<usize> {
    let _write = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut changed = 0;
    for name in destinations(&StorageConfig::load()?, kind, prefix, true)? {
        let store = config::record_store(&name)?;
        for body in store.records(kind)? {
            // One that cannot be read stays as it is; `entries` names it
            let Ok(mut record) = serde_json::from_str::<Record>(&body) else { continue };
            if record.org_id != from || !record.id.starts_with(prefix) { continue; }
            record.org_id = to.into();
            store.put_record(kind, &record.id, to, &serde_json::to_string(&record)?)?;
            changed += 1;
        }
    }
    Ok(changed)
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
    unreadable::forget(kind, id);
    Ok(())
}

#[cfg(test)]
#[path = "test_record_routing.rs"]
mod tests;

#[cfg(test)]
#[path = "test_record_copy.rs"]
mod copy_tests;
