//! What becomes of the projects of an organisation that is removed: each goes back to its owner's
//! Personal with what lies in it. No file of a user is changed.
use super::projects::{lock, Projects};
use crate::memory::{all_sessions, backends::records, directory, store_for, HeaderChange, SessionHeader};
use anyhow::Result;

/// In the id of a session of a chat's agent
const NESTED: &str = "/agents/";

/// Moves every project of `org` to its owner's Personal; the number of moved projects. Stopped at any
/// point it can be called again: a project itself is written last, after all that is found through it.
pub fn projects_to_personal(org: &str) -> Result<usize> {
    super::artifacts::leave_org(org)?;
    let projects = Projects::shared();
    let mut moved = 0;
    let found: Vec<_> = projects.list()?.into_iter().filter(|found| found.project.org() == org).collect();
    let sessions = if found.is_empty() { Vec::new() } else { all_sessions(None) };
    for found in found {
        let (id, owner) = (found.project.id.as_str(), found.project.owner());
        let personal = directory::personal_org(owner);
        if personal == org { continue; }
        // Before the move the machine's own user could use its connections only as an admin of the
        // organisation; as the owner of a project in Personal it could, so they go
        if owner == directory::LOCAL_USER && !directory::manages(org, owner)? {
            crate::plugins::http::connection::remove_all(id)?;
        }
        let of_project = |header: &&SessionHeader| header.project_id.as_deref() == Some(id);
        for header in sessions.iter().filter(of_project).filter(|header| header.org_id.as_deref() == Some(org)) {
            chat_to_personal(header, org)?;
        }
        {
            let _guard = lock();
            for kind in ["project_memory", "automation", "automation_run"] {
                records::change_org(kind, &format!("{id}/"), org, &personal)?;
            }
            projects.move_to(id, &personal)?;
        }
        // An automation and its runs follow by themselves; a database also keeps their organisation in a column
        for header in sessions.iter().filter(of_project).filter(|header| matches!(header.kind.as_deref(), Some("automation" | "run"))) {
            store_for(&header.id).set_header(&header.id, HeaderChange::default())?;
        }
        moved += 1;
    }
    Ok(moved)
}

/// A chat of a project stays with who owns it, which may be another person than the project's owner.
/// It is no longer shared with an organisation; named members keep it.
fn chat_to_personal(header: &SessionHeader, org: &str) -> Result<()> {
    let personal = directory::personal_org(directory::owner_of(header));
    if !header.id.contains(NESTED) {
        records::change_org("agent", &format!("{}{}", header.id, NESTED), org, &personal)?;
    }
    let share = (header.share.as_deref() == Some("org")).then_some(None);
    store_for(&header.id).set_header(&header.id, HeaderChange { org_id: Some(Some(personal)), share, ..Default::default() })?;
    Ok(())
}

#[cfg(test)]
#[path = "test_org_end.rs"]
mod tests;
