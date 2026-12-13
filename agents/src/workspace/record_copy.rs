//! Native sources of project records for an offline storage copy.
use super::{agent_folders, memory, project_id, projects::Projects, same_file, split_front_matter, AGENT_FOLDERS};
use crate::memory::directory;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct CopyProject {
    pub id: String,
    pub root: PathBuf,
    pub private: Option<PathBuf>,
}

/// All registered projects and the default and selected workspaces. Other directories have no
/// persistent project registration and are not discovered by traversing the user's disk.
pub fn projects(current: Option<&Path>) -> Result<Vec<CopyProject>> {
    let mut found: Vec<_> = Projects::shared().native_projects()?.into_iter().map(|p| CopyProject {
        id: p.project.id.clone(),
        private: (!same_file(&p.folder, &p.work_dir)).then_some(p.folder),
        root: p.work_dir,
    }).collect();
    let default = cluaiz_core::EnvironmentManager::current().default_workspace_dir();
    for root in current.into_iter().chain(std::iter::once(default.as_path())) {
        if found.iter().any(|p| same_file(&p.root, root)) { continue; }
        let id = project_id(root).map_err(anyhow::Error::msg)?;
        // A selected subfolder can share an unregistered repository id with its root. Keep the
        // selected path in that case since its scan includes both the subfolder and repository root.
        if found.iter().any(|p| p.id == id) { continue; }
        found.push(CopyProject { id, root: root.to_owned(), private: None });
    }
    Ok(found)
}

pub(crate) struct Fact {
    pub id: String,
    pub org: String,
    pub text: String,
    pub private: bool,
}

pub(crate) fn facts(project: &CopyProject) -> Result<Vec<Fact>> {
    let home = cluaiz_core::EnvironmentManager::current().global_dir;
    let (_, folders) = agent_folders(&project.root, Some(&home));
    let sources = project.private.iter().map(|path| (path.as_path(), true))
        .chain(folders.into_iter().rev().map(|path| (path, false)));
    let mut facts = BTreeMap::new();
    let org = directory::personal_org(directory::LOCAL_USER);
    for (root, private) in sources {
        for agent in AGENT_FOLDERS.iter().take(if private { 1 } else { AGENT_FOLDERS.len() }) {
            let dir = root.join(agent).join("memory");
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e).with_context(|| format!("Reading project memory in {}", dir.display())),
            };
            let base = root.canonicalize()?;
            for entry in entries {
                let path = entry?.path();
                if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) { continue; }
                let resolved = path.canonicalize()?;
                anyhow::ensure!(resolved.starts_with(&base), "Project memory is outside its project folder");
                if !resolved.is_file() { continue; }
                let name = path.file_stem().and_then(|name| name.to_str()).context("Project memory filename")?;
                if facts.contains_key(name) { continue; }
                let text = std::fs::read_to_string(resolved)?;
                anyhow::ensure!(name == memory::slug(name) && split_front_matter(&text).0.get("name").and_then(|value| value.as_str()) == Some(name),
                    "Project memory filename and front matter name must match a fact id: {}", path.display());
                facts.insert(name.to_string(), Fact { id: format!("{}/{name}", project.id), org: org.clone(), text, private });
            }
        }
    }
    Ok(facts.into_values().collect())
}
