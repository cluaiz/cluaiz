//! `storage.copy` for Engine records (users, notes, agents, projects and the rest of `records::KINDS`).
//! Between two database stores every kind is copied as envelopes (`records::copy_kind`). When one
//! side is `files`, the kinds that keep native files there go through their own snapshot and merge
//! functions; kinds with no installed extension are listed in `not_copied`. Prompt overrides
//! of other organisations than this home's working one are not written into its prompt files.
use super::{config, records};
use crate::memory::{activity, agents, directory, notes};
use crate::workspace::record_copy::{self, CopyProject};
use anyhow::{Context, Result};
use serde_json::{json, Value};

/// Record id, organisation id, and native file body.
pub type Row = (String, String, String);

/// Kinds whose native files have a snapshot and a merge function.
const NATIVE: &[&str] = &["user", "org", "org_rules", "activity", "note", "note_sequence", "agent", "project", "prompt"];

fn native_rows(kind: &str) -> Result<Vec<Row>> {
    Ok(match kind {
        "user" | "org" | "org_rules" => directory::native_records(kind)?,
        "agent" => agents::native_records()?,
        "project" => crate::workspace::projects::Projects::shared().native_records()?,
        "activity" => activity::native_snapshot()?.into_iter().map(|line| {
            let id = line["id"].as_str().context("activity id")?.to_string();
            Ok((id, line["org"].as_str().unwrap_or_default().to_string(), serde_json::to_string(&line)?))
        }).collect::<Result<_>>()?,
        "note" | "note_sequence" => {
            let (list, highest) = notes::NoteStore::shared().native_snapshot()?;
            if kind == "note_sequence" {
                vec![("highest".into(), directory::personal_org(directory::LOCAL_USER), highest.to_string())]
            } else {
                list.iter().map(|note| Ok((note.id.clone(), directory::personal_org(note.user.as_deref().unwrap_or(directory::LOCAL_USER)), cluaiz_core::later::saved(|| serde_json::to_string(note))?))).collect::<Result<_>>()?
            }
        }
        "prompt" => {
            let org = directory::working_org(directory::LOCAL_USER)?;
            cluaiz_core::prompts::Store::current().native_records().map_err(anyhow::Error::msg)?.into_iter()
                .map(|(id, record)| Ok((format!("{org}/{id}"), org.clone(), serde_json::to_string(&record)?))).collect::<Result<_>>()?
        }
        _ => anyhow::bail!("No native reader for {kind}"),
    })
}

/// `sequence` is the copied `note_sequence` row, merged together with the notes.
fn merge_native(kind: &str, rows: &[Row], sequence: &[Row]) -> Result<()> {
    match kind {
        "user" | "org" | "org_rules" => for (id, org, body) in rows { directory::merge_native(kind, id, org, body)? },
        "agent" => for (id, org, body) in rows { agents::merge_native(id, org, body)? },
        "project" => for (id, org, body) in rows { crate::workspace::projects::Projects::shared().merge_native(id, org, body)?; },
        "activity" => activity::merge_native(&rows.iter().map(|row| Ok(serde_json::from_str(&row.2)?)).collect::<Result<Vec<Value>>>()?)?,
        "note" => {
            let list = rows.iter().map(|row| Ok(serde_json::from_str(&row.2)?)).collect::<Result<Vec<notes::Note>>>()?;
            let highest = sequence.iter().map(|row| row.2.parse::<u64>().context("Invalid note sequence")).sum::<Result<u64>>()?;
            notes::NoteStore::shared().merge_native(&list, highest)?;
        }
        "note_sequence" => {}
        "prompt" => {
            let org = directory::working_org(directory::LOCAL_USER)?;
            let store = cluaiz_core::prompts::Store::current();
            // Only this home's working organisation has prompt files here
            anyhow::ensure!(rows.iter().all(|row| row.1 == org), "Cannot restore another organisation's prompt files");
            for (key, _, body) in rows {
                let id = key.strip_prefix(&format!("{org}/")).context("Invalid prompt record id")?;
                store.merge_native(id, &serde_json::from_str(body)?).map_err(anyhow::Error::msg)?;
            }
        }
        _ => anyhow::bail!("No native writer for {kind}"),
    }
    Ok(())
}

/// Check a standalone copy without extension writers. CEP checks its installed writers during copy.
pub fn check_switch_to_files(source: &dyn crate::memory::EventStore) -> Result<()> {
    for &kind in records::KINDS.iter().filter(|kind| **kind != "project_memory" && !NATIVE.contains(kind)) {
        anyhow::ensure!(source.records(kind)?.is_empty(), "The files store cannot receive {kind} records");
    }
    Ok(())
}

/// Copies every record kind from one named store to another. Like `copy_kind`, it needs every other
/// writer stopped for the whole copy and does not roll back earlier writes when a later kind fails.
pub fn copy_records(from: &str, to: &str) -> Result<Value> {
    copy_records_for_workspace(from, to, None, |_, _| Ok(None))
}

/// Extensions can provide snapshots of project files owned outside the Engine crate.
pub fn copy_records_for_workspace(
    from: &str, to: &str, current: Option<&std::path::Path>,
    extension_rows: impl Fn(&str, &[CopyProject]) -> Result<Option<Vec<Row>>>,
) -> Result<Value> {
    copy_with_extensions(from, to, current, extension_rows, |_, _, _| Ok(false))
}

pub fn copy_with_extensions(
    from: &str, to: &str, current: Option<&std::path::Path>,
    extension_rows: impl Fn(&str, &[CopyProject]) -> Result<Option<Vec<Row>>>,
    restore: impl Fn(&str, &[CopyProject], &[Row]) -> Result<bool>,
) -> Result<Value> {
    // Only the built-in files store has feature-owned native files. A named JSONL store
    // has its own directory and keeps record envelopes, just like a database.
    let (from_files, to_files) = (from == config::FILES, to == config::FILES);
    anyhow::ensure!(!(from_files && to_files), "Both stores keep native files; nothing to copy");
    let (source, target) = (config::named_store(from)?, config::named_store(to)?);
    let selected = config::StorageConfig::load()?;
    let source_owns = |project: &str| selected.resolve("", Some(project)).primary == from;
    let projects = if from_files || to_files { record_copy::projects(current)? } else { Vec::new() };
    if to_files {
        // Metadata alone may describe another machine. Do not grant it local write access.
        for (id, _, body) in records::envelopes(source.as_ref(), "project")? {
            let project: crate::workspace::projects::Project = serde_json::from_str(&body)?;
            if project.kind == "linked" {
                let path = std::path::Path::new(project.path.as_deref().context("Missing linked path")?);
                anyhow::ensure!(projects.iter().any(|p| p.id == id && crate::workspace::same_file(&p.root, path)),
                    "Link this project locally before restoring its files: {id}");
            }
        }
    }
    let (mut copied, mut not_copied) = (serde_json::Map::new(), Vec::new());
    for kind in records::KINDS.iter().copied() {
        if !(from_files || to_files) {
            copied.insert(kind.into(), json!(records::copy_kind(source.as_ref(), target.as_ref(), kind)?));
            continue;
        }
        if !NATIVE.contains(&kind) {
            if to_files {
                // Projects have just been restored. Resolve IDs against this home's folders.
                let local = record_copy::projects(current)?;
                let rows = records::envelopes(source.as_ref(), kind)?;
                if kind == "project_memory" {
                    for (id, org, body) in &rows {
                        let raw = source.record(kind, id)?.context("Missing project memory")?;
                        let envelope: Value = serde_json::from_str(&raw)?;
                        anyhow::ensure!(envelope["body"] == *body && envelope["org_id"] == *org, "Project memory changed during copy");
                        let private = envelope["native"]["project_home"].as_bool().context("Missing project memory location")?;
                        record_copy::restore_fact(&local, id, org, body, private)?;
                    }
                } else if !restore(kind, &local, &rows)? {
                    not_copied.push(kind);
                    continue;
                }
                copied.insert(kind.into(), json!(rows.len()));
            } else if from_files && kind == "project_memory" {
                let mut count = 0;
                for project in projects.iter().filter(|project| source_owns(&project.id)) {
                    for fact in record_copy::facts(project)? {
                        records::put_envelope_with_hint(target.as_ref(), kind, &fact.id, &fact.org, &fact.text, Some(json!({"project_home": fact.private})))?;
                        count += 1;
                    }
                }
                copied.insert(kind.into(), json!(count));
            } else if let Some(rows) = extension_rows(kind, &projects)? {
                let mut ids = std::collections::BTreeSet::new();
                anyhow::ensure!(rows.iter().all(|row| ids.insert(&row.0)), "Duplicate native {kind} record id");
                for (id, org, body) in &rows { records::put_envelope(target.as_ref(), kind, id, org, body)?; }
                copied.insert(kind.into(), json!(rows.len()));
            } else {
                not_copied.push(kind);
            }
            continue;
        }
        let mut rows = if from_files { native_rows(kind)? } else { records::envelopes(source.as_ref(), kind)? };
        if from_files && kind == "project" { rows.retain(|row| source_owns(&row.0)); }
        if to_files {
            let sequence = if kind == "note" && !from_files { records::envelopes(source.as_ref(), "note_sequence")? } else { Vec::new() };
            merge_native(kind, &rows, &sequence)?;
        } else {
            for (id, org, body) in &rows { records::put_envelope(target.as_ref(), kind, id, org, body)?; }
        }
        copied.insert(kind.into(), json!(rows.len()));
    }
    Ok(json!({ "copied": copied, "not_copied": not_copied }))
}

#[cfg(test)]
#[path = "test_copy_records.rs"]
mod tests;
