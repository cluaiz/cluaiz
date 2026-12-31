//! Native session discovery includes the same agents/runs hierarchy as session_stem.
use crate::memory::unreadable;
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
        let name = dir.strip_prefix(root.join("sessions")).unwrap_or(&dir).to_string_lossy().replace('\\', "/");
        // Only a chat without a header is read from its log: one whose header cannot be read may be anybody's
        if let Ok(Some(header)) = unreadable::file("session", &name, &dir.join("session.json")).map(|header| header.or_else(|| JsonlStore::header_from_log(&dir))) {
            if filter.matches(&header) { headers.push(header); }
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
        assert_eq!(store.list_sessions(&SessionFilter {project_id:Some("other".into()), ..Default::default()})?.len(), 0);
        crate::memory::test_home::remove_folder(root)?;
        Ok(())
    }

    #[test]
    fn parent_and_kind_find_nested_sessions_of_an_automation() -> Result<()> {
        let root = std::env::temp_dir().join(format!("cluaiz-nested-filter-{}", uuid::Uuid::new_v4().simple()));
        let store = JsonlStore::new(root.clone());
        let child = |kind: &str, parent: &str| HeaderChange { kind: Some(Some(kind.into())), parent: Some(Some(parent.into())), ..Default::default() };
        store.set_header("auto_p_daily", HeaderChange { kind: Some(Some("automation".into())), ..Default::default() })?;
        store.set_header("auto_p_daily/runs/run_1", child("run", "auto_p_daily"))?;
        store.set_header("auto_p_daily/agents/chat_1", child("chat", "auto_p_daily"))?;
        store.set_header("auto_p_daily/runs/run_1/agents/helper", child("agent", "auto_p_daily/runs/run_1"))?;
        store.set_header("plain", HeaderChange::default())?;
        let ids = |filter: SessionFilter| -> Result<Vec<String>> {
            let mut ids: Vec<String> = store.list_sessions(&filter)?.into_iter().map(|h| h.id).collect();
            ids.sort();
            Ok(ids)
        };
        assert_eq!(ids(SessionFilter { parent: Some("auto_p_daily".into()), ..Default::default() })?, ["auto_p_daily/agents/chat_1", "auto_p_daily/runs/run_1"]);
        assert_eq!(ids(SessionFilter { parent: Some("auto_p_daily/runs/run_1".into()), ..Default::default() })?, ["auto_p_daily/runs/run_1/agents/helper"]);
        assert_eq!(ids(SessionFilter { kinds: vec!["chat".into()], ..Default::default() })?, ["auto_p_daily/agents/chat_1", "plain"]);
        assert_eq!(ids(SessionFilter { parent: Some("auto_p_daily".into()), kinds: vec!["run".into()], ..Default::default() })?, ["auto_p_daily/runs/run_1"]);
        assert_eq!(ids(SessionFilter::default())?.len(), 5);
        crate::memory::test_home::remove_folder(root)?;
        Ok(())
    }
}
