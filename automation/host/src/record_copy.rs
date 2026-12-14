//! Exports the native files that Automation owns. Run logs and headers are copied as sessions.
use crate::runs::{automation_session, native_project_paths, SessionRuns};
use anyhow::{Context, Result};
use cluaiz_agents::memory::{backends::config, backends::copy_records::Row, directory, SessionFilter};
use cluaiz_agents::workspace::record_copy::CopyProject;
use cluaiz_automation::{format::{check::valid_name, Format}, journal::RunStore};
use std::{collections::BTreeSet, fs, io::ErrorKind, path::Path};

/// The JSON objects written by Automation's settings, run and trigger state writers.
const STATE_FILES: &[&str] = &["settings.json", "previous.json", "idempotency.json", "triggers.json", "dedupe.json"];

fn read_file(root: &Path, file: &Path) -> Result<Option<String>> {
    let resolved = match file.canonicalize() {
        Ok(path) => path,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(resolved.starts_with(root.canonicalize()?), "Automation file is outside its copy root");
    Ok(Some(fs::read_to_string(resolved)?))
}

fn definitions(root: &Path) -> Result<Vec<(String, String, String)>> {
    let dir = root.join(".agents").join("automations");
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut definitions = Vec::new();
    let mut names = BTreeSet::new();
    for entry in files {
        let entry = entry?;
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        let Some((_, name)) = Format::of_file(file) else { continue };
        anyhow::ensure!(valid_name(name), "Invalid native automation name: {name}");
        if let Some(text) = read_file(root, &entry.path())? {
            anyhow::ensure!(names.insert(name.to_owned()), "More than one native definition for {name}");
            definitions.push((name.to_owned(), file.to_owned(), text));
        }
    }
    Ok(definitions)
}
fn record_org<'a>(
    headers: &'a std::collections::BTreeMap<String, String>, session: &str, fallback: &'a str, ambiguous: bool,
) -> Result<&'a str> {
    anyhow::ensure!(!ambiguous, "Native automation files share one location across organisations: {session}");
    let owner = headers.get(session).map_or(fallback, String::as_str);
    anyhow::ensure!(owner == fallback, "Native automation session belongs to another organisation: {session}");
    Ok(owner)
}

fn local_folders(projects: &[CopyProject]) -> Result<Vec<std::path::PathBuf>> {
    let mut folders: Vec<_> = projects.iter().map(|p| p.root.clone()).collect();
    for folder in native_project_paths(true) {
        let root = Path::new(&folder);
        if root.is_absolute() && !folders.iter().any(|known| cluaiz_agents::workspace::same_file(known, root)) {
            anyhow::ensure!(root.is_dir(), "A recorded native automation workspace is unavailable: {}", root.display());
            folders.push(root.to_owned());
        }
    }

    Ok(folders)
}

pub fn rows(kind: &str, projects: &[CopyProject]) -> Result<Option<Vec<Row>>> {
    if !matches!(kind, "automation" | "automation_run") { return Ok(None); }
    let _guard = cluaiz_automation::store::lock();
    let org = directory::working_org(directory::LOCAL_USER).map_err(anyhow::Error::msg)?;
    let ambiguous = directory::orgs_of(directory::LOCAL_USER)?.len() > 1;
    let source = config::named_store(config::FILES)?;
    let headers = source.list_sessions(&SessionFilter::default())?;
    let owners = headers.iter().filter(|header| header.kind.as_deref() == Some("automation"))
        .map(|header| (header.id.clone(), directory::org_of(header))).collect();
    let settings = config::StorageConfig::load()?;
    let runs = SessionRuns;
    let paths = cluaiz_automation::journal::Paths(std::sync::Arc::new(SessionRuns));
    let folders = local_folders(projects)?;
    let mut rows = Vec::new();
    for folder in folders {
        let store = cluaiz_automation::store::Store::new(paths.clone(), &folder)?;
        let scope = store.scope_text();
        let project_id = crate::records::record_project_id(&scope)?;
        if settings.resolve("", Some(&project_id)).primary != config::FILES { continue; }
        let definitions = definitions(&store.project)?;
        if kind == "automation" {
            for (name, file, text) in definitions {
                let session = automation_session(&scope, &name);
                let org = record_org(&owners, &session, &org, ambiguous)?;
                rows.push((format!("{project_id}/{org}/{file}"), org.into(), text));
            }
            continue;
        }
        let mut names: BTreeSet<_> = definitions.into_iter().map(|(name, _, _)| name).collect();
        for header in headers.iter().filter(|header| header.kind.as_deref() == Some("automation") && header.project_id.as_deref() == Some(project_id.as_str())) {
            let name = header.automation.as_deref().context("Automation session has no name")?;
            if valid_name(name) && automation_session(&scope, name) == header.id {
                names.insert(name.to_owned());
            }
        }
        for name in names {
            let dir = runs.state_dir(&scope, &name);
            let session = automation_session(&scope, &name);
            for &file in STATE_FILES {
                let Some(text) = read_file(&runs.root(), &dir.join(file))? else { continue };
                let org = record_org(&owners, &session, &org, ambiguous)?;
                let _: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).with_context(|| format!("Invalid automation state: {file}"))?;
                rows.push((format!("{project_id}/{org}/{name}/{file}"), org.into(), text));
            }
        }
    }
    Ok(Some(rows))
}

/// Restore only locally resolved workspaces. Database keys never supply folder paths.
pub fn restore(kind: &str, projects: &[CopyProject], rows: &[Row]) -> Result<bool> {
    use cluaiz_agents::workspace::record_copy::restore_file;
    if !matches!(kind, "automation" | "automation_run") { return Ok(false); }
    if rows.is_empty() { return Ok(true); }
    let _guard = cluaiz_automation::store::lock();
    let owner = directory::working_org(directory::LOCAL_USER).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(directory::orgs_of(directory::LOCAL_USER)?.len() <= 1, "Ambiguous native automation owner");
    let paths = cluaiz_automation::journal::Paths(std::sync::Arc::new(SessionRuns));
    let mut stores = std::collections::BTreeMap::new();
    for folder in local_folders(projects)? {
        let store = cluaiz_automation::store::Store::new(paths.clone(), &folder)?;
        anyhow::ensure!(cluaiz_agents::workspace::same_file(&folder, &store.project), "Automation project folder changed");
        let id = crate::records::record_project_id(&store.scope_text())?;
        anyhow::ensure!(stores.insert(id, store).is_none(), "Duplicate automation workspace");
    }
    // Validate the entire kind before replacing any file. A later foreign row
    // must not leave earlier rows installed after a rejected restore.
    let native = config::named_store(config::FILES)?;
    let mut pending = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for (key, org, body) in rows {
        let (id, suffix) = key.split_once('/').context("Missing automation project")?;
        let (scope, file) = suffix.split_once('/').context("Missing automation owner")?;
        anyhow::ensure!(scope == owner && org == &owner, "Invalid automation owner");
        let store = stores.get(id).context("Unknown automation project")?;
        let name = if kind == "automation" {
            let (_, name) = Format::of_file(file).context("Invalid automation file")?;
            anyhow::ensure!(valid_name(name) && !file.contains(['/', '\\', ':']) && seen.insert((id, name)), "Invalid or duplicate automation");
            let existing = definitions(&store.project)?;
            anyhow::ensure!(!existing.iter().any(|(n, f, _)| n == name && f != file), "Conflicting native automation format");
            pending.push((store.project.clone(), store.dir().join(file), body));
            name
        } else {
            let (name, state) = file.split_once('/').context("Missing automation state file")?;
            anyhow::ensure!(valid_name(name) && STATE_FILES.contains(&state), "Invalid automation state path");
            let _: serde_json::Map<String, serde_json::Value> = serde_json::from_str(body)?;
            anyhow::ensure!(seen.insert((id, file)), "Duplicate automation state");
            pending.push((SessionRuns.root(), SessionRuns.state_dir(&store.scope_text(), name).join(state), body));
            name
        };
        let session = automation_session(&store.scope_text(), name);
        if let Some(header) = native.header(&session)? {
            anyhow::ensure!(directory::org_of(&header) == owner, "Native automation session belongs to another organisation: {session}");
        }
    }
    for (root, path, body) in pending {
        if kind == "automation_run" { fs::create_dir_all(&root)?; }
        restore_file(&root, &path, body)?;
    }
    Ok(true)
}

#[cfg(test)]
#[path = "test_copy_owner.rs"]
mod tests;
