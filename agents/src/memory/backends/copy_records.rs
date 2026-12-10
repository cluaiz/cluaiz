//! `storage.copy` for Engine records (users, notes, agents, projects and the rest of `records::KINDS`).
//! Between two database stores every kind is copied as envelopes (`records::copy_kind`). When one
//! side is `files`, the kinds that keep native files there go through their own snapshot and merge
//! functions; the kinds without a native reader yet are listed in `not_copied`. Prompt overrides
//! of other organisations than this home's working one are not written into its prompt files.
use super::{config, records};
use crate::memory::{activity, agents, directory, notes};
use anyhow::{Context, Result};
use serde_json::{json, Value};

type Row = (String, String, String);

/// Kinds whose native files have a snapshot and a merge function.
const NATIVE: &[&str] = &["user", "org", "org_rules", "activity", "note", "note_sequence", "agent", "project", "prompt"];

fn is_files(name: &str) -> Result<bool> {
    let spec = config::StorageConfig::load()?.spec(name).with_context(|| format!("Store '{name}' does not exist"))?;
    Ok(spec.kind == "files")
}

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
                list.iter().map(|note| Ok((note.id.clone(), directory::personal_org(note.user.as_deref().unwrap_or(directory::LOCAL_USER)), serde_json::to_string(note)?))).collect::<Result<_>>()?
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
            for (key, _, body) in rows.iter().filter(|row| row.1 == org) {
                let id = key.strip_prefix(&format!("{org}/")).context("Invalid prompt record id")?;
                store.merge_native(id, &serde_json::from_str(body)?).map_err(anyhow::Error::msg)?;
            }
        }
        _ => anyhow::bail!("No native writer for {kind}"),
    }
    Ok(())
}

/// Copies every record kind from one named store to another. Like `copy_kind`, it needs every other
/// writer stopped for the whole copy and does not roll back earlier writes when a later kind fails.
pub fn copy_records(from: &str, to: &str) -> Result<Value> {
    let (from_files, to_files) = (is_files(from)?, is_files(to)?);
    anyhow::ensure!(!(from_files && to_files), "Both stores keep native files; nothing to copy");
    let (source, target) = (config::named_store(from)?, config::named_store(to)?);
    let (mut copied, mut not_copied) = (serde_json::Map::new(), Vec::new());
    for kind in records::KINDS.iter().copied() {
        if !(from_files || to_files) {
            copied.insert(kind.into(), json!(records::copy_kind(source.as_ref(), target.as_ref(), kind)?));
            continue;
        }
        if !NATIVE.contains(&kind) { not_copied.push(kind); continue; }
        let rows = if from_files { native_rows(kind)? } else { records::envelopes(source.as_ref(), kind)? };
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
