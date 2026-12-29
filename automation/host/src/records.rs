//! Automation's existing RunStore bridge to the Engine's record primary and outboxes.
use cluaiz_agents::{memory::backends::records, workspace};
use std::io::{Error, Result};

pub(super) fn record_project_id(project: &str) -> Result<String> {
    if std::path::Path::new(project).is_absolute() {
        workspace::project_id(std::path::Path::new(project)).map_err(Error::other)
    } else {
        if project.is_empty() || project.contains(['/', '\\', ':']) || project.chars().any(char::is_control) || matches!(project, "." | "..") { return Err(Error::other("Invalid project id")); }
        Ok(project.to_string())
    }
}

/// The key begins with the project alone: an id is given once, and the organisation is the project's
fn scope(project: &str, kind: &str) -> Result<(String, String)> {
    if !matches!(kind, "automation" | "automation_run") { return Err(Error::other("Invalid automation record kind")); }
    let id = record_project_id(project)?;
    let org = workspace::project_org(&id).map_err(Error::other)?;
    Ok((format!("{id}/"), org))
}

fn key(prefix: &str, name: &str) -> Result<String> {
    if name.is_empty() || name.chars().any(char::is_control) || name.contains(['\\', ':']) || name.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(Error::other("Invalid automation record name"));
    }
    Ok(format!("{prefix}{name}"))
}

pub fn list(project: &str, kind: &str) -> Result<Option<Vec<(String, String)>>> {
    let (prefix, org) = scope(project, kind)?;
    if records::files_primary(kind, &prefix).map_err(Error::other)? { return Ok(None); }
    records::list_prefix_for_org(kind, &prefix, &org).map_err(Error::other)?
        .into_iter().map(|(id, body)| {
            let name = id.strip_prefix(&prefix).ok_or_else(|| Error::other("Invalid automation record scope"))?;
            key(&prefix, name)?;
            Ok((name.to_owned(), body))
        }).collect::<Result<Vec<_>>>().map(Some)
}

pub fn put(project: &str, kind: &str, name: &str, body: &str) -> Result<()> {
    let (prefix, org) = scope(project, kind)?;
    records::put_native(kind, &key(&prefix, name)?, &org, body).map_err(Error::other)
}

pub fn delete(project: &str, kind: &str, name: &str) -> Result<()> {
    let (prefix, _) = scope(project, kind)?;
    records::delete_native(kind, &key(&prefix, name)?).map_err(Error::other)
}

#[cfg(test)]
#[path = "test_records.rs"]
mod tests;

#[cfg(test)]
#[path = "test_store_primary.rs"]
mod store_tests;
