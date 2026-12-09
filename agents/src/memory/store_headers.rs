//! Native session discovery includes the same agents/runs hierarchy as session_stem.
use super::{JsonlStore, SessionFilter, SessionHeader};
use anyhow::Result;
use std::path::{Path, PathBuf};

fn folders(path: &Path) -> Result<Vec<PathBuf>> {
    match std::fs::read_dir(path) {
        Ok(entries) => entries.map(|entry| { let entry = entry?; Ok(entry.file_type()?.is_dir().then(|| entry.path())) }).filter_map(|entry| entry.transpose()).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn list(root: &Path, filter: &SessionFilter) -> Result<Vec<SessionHeader>> {
    let mut pending = folders(&root.join("sessions"))?;
    let mut headers = Vec::new();
    while let Some(dir) = pending.pop() {
        if let Some(header) = JsonlStore::read_header_file(&dir.join("session.json")).or_else(|| JsonlStore::header_from_log(&dir)) {
            if filter.project_id.is_none() || header.project_id == filter.project_id { headers.push(header); }
        }
        for kind in ["agents", "runs"] { pending.extend(folders(&dir.join(kind))?); }
    }
    headers.sort_by(|a, b| b.updated.cmp(&a.updated));
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{EventStore, HeaderChange};
    #[test]
    fn nested_runs_and_agents_are_listed_from_the_configured_root() -> Result<()> {
        let root = std::env::temp_dir().join(format!("cluaiz-nested-headers-{}",uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        for id in ["auto_test", "auto_test/runs/run_test", "auto_test/runs/run_test/agents/helper"] {
            store.set_header(id, HeaderChange { project_id: Some(Some("project".into())), ..Default::default() })?;
        }
        assert_eq!(store.list_sessions(&SessionFilter::default())?.len(), 3);
        assert_eq!(store.list_sessions(&SessionFilter {project_id:Some("other".into())})?.len(), 0);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
