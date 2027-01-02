//! The work folder of an organisation, beside `workspace/`, which is Personal's alone.
//!
//! ```text
//! <CLUAIZ_HOME>/organisations/<org id>/
//!   CLUAIZ.md                       its main file, read in every chat of the organisation
//!   .agents/                        AGENTS.md, rules/, skills/, agents/, automations/, memory/: for everybody in it
//!   teams/<team id>/team.json       the team, its users and projects; beside it the team's own .agents/
//!   users/<user id>/.agents/        what one user has in this organisation only
//!   projects/<project id>/          every project of the organisation
//!   .artifact/<artifact id>/        what the AI made in it
//! ```
//!
//! Folders are named by ids, so a new name moves nothing. What is missing is made; what is there is never
//! written over.

use super::*;

/// The folders of every `.agents/`
const AGENT_PARTS: [&str; 5] = ["rules", "skills", "agents", "automations", "memory"];

/// `<CLUAIZ_HOME>/organisations`, or that of a test's own folder
pub fn homes_root() -> PathBuf {
    TEST_ROOT.with(|root| root.borrow().clone()).unwrap_or_else(|| cluaiz_core::EnvironmentManager::current().global_dir).join("organisations")
}

/// The work folder of an organisation. Personal has none: its folder is `workspace/`
pub fn org_home(org: &str) -> Option<PathBuf> {
    (valid_id(org) && !is_personal_org(org)).then(|| homes_root().join(org))
}

pub fn team_home(org: &str, team: &str) -> Option<PathBuf> {
    org_home(org).filter(|_| valid_id(team)).map(|home| home.join("teams").join(team))
}

/// What a user has in this organisation only
pub fn user_home(org: &str, user: &str) -> Option<PathBuf> {
    org_home(org).filter(|_| valid_id(user)).map(|home| home.join("users").join(user))
}

pub fn org_projects(org: &str) -> Option<PathBuf> {
    org_home(org).map(|home| home.join("projects"))
}

/// An empty file, when there is none
fn touch(path: &std::path::Path) -> Result<()> {
    match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
        Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => Err(error.into()),
        _ => Ok(()),
    }
}

/// `.agents/` with its folders and an empty `AGENTS.md` in `folder`
pub(super) fn make_agents(folder: &std::path::Path) -> Result<()> {
    let agents = folder.join(".agents");
    for part in AGENT_PARTS { std::fs::create_dir_all(agents.join(part))?; }
    touch(&agents.join("AGENTS.md"))
}

/// Makes what is missing in the work folder of an organisation. Also for one of 0.4.0, which had none: its
/// instructions come here from `memory/orgs/<id>/AGENTS.md`
pub fn make_home(org: &Org) -> Result<()> {
    let Some(home) = org_home(&org.id) else { return Ok(()) };
    let known = home.join(".agents").is_dir();
    for part in ["teams", "users", "projects", ".artifact"] { std::fs::create_dir_all(home.join(part))?; }
    if !known {
        let (old, new) = (org_dir(&org.id).join("AGENTS.md"), home.join(".agents").join("AGENTS.md"));
        if old.is_file() && !new.exists() {
            std::fs::create_dir_all(home.join(".agents"))?;
            std::fs::rename(old, new)?;
        }
    }
    make_agents(&home)?;
    touch(&home.join("CLUAIZ.md"))?;
    for user in std::iter::once(&org.owner).chain(org.members.iter().map(|member| &member.user)) {
        let Some(folder) = user_home(&org.id, user) else { continue };
        if !folder.join(".agents").is_dir() { make_agents(&folder)?; }
        if folder.join(LEFT).exists() { std::fs::remove_file(folder.join(LEFT))?; }
    }
    Ok(())
}

/// In the folder of a user who is no longer in the organisation: since when
const LEFT: &str = "left.json";

#[derive(Serialize, Deserialize)]
struct Left {
    at: chrono::DateTime<chrono::Utc>,
}

/// What somebody had in an organisation is closed the moment they are out of it (`homes::role`), and deleted after the
/// organisation's `delete_after_days`. Who comes back before has it again. The day counts from the first check that
/// misses them, so it makes no difference how they left. Returns the folders that were deleted
pub fn remove_left(now: chrono::DateTime<chrono::Utc>) -> Result<Vec<PathBuf>> {
    let mut gone = Vec::new();
    for org in list_orgs()?.into_iter().filter(|org| !is_personal_org(&org.id)) {
        let Some(users) = org_home(&org.id).map(|home| home.join("users")) else { continue };
        let days = org.settings.delete_after_days.map_or(DEFAULT_DELETE_AFTER_DAYS, i64::from);
        for entry in std::fs::read_dir(users).into_iter().flatten().flatten() {
            let (folder, user) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if !valid_id(&user) || !entry.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
            let mark = folder.join(LEFT);
            if org.role_of(&user).is_some() {
                if mark.exists() { std::fs::remove_file(mark)?; }
                continue;
            }
            match std::fs::read(&mark).ok().and_then(|text| serde_json::from_slice::<Left>(&text).ok()) {
                None => write_json(&mark, &Left { at: now })?,
                Some(left) if left.at + chrono::Duration::days(days) <= now => { std::fs::remove_dir_all(&folder)?; gone.push(folder); }
                Some(_) => {}
            }
        }
    }
    Ok(gone)
}

/// At start: the main file of Personal, and the folder of every organisation. One that cannot be made is
/// named in the log and keeps nobody from the others
pub fn make_homes() {
    let personal = cluaiz_core::EnvironmentManager::current().global_dir;
    if let Err(error) = std::fs::create_dir_all(&personal).map_err(anyhow::Error::from).and_then(|()| touch(&personal.join("CLUAIZ.md"))) {
        tracing::warn!("[Orgs] CLUAIZ.md was not made: {error:#}");
    }
    let orgs = list_primary::<Org>("org", orgs_dir(), "org.json").unwrap_or_else(|error| { tracing::warn!("[Orgs] The organisations cannot be read: {error:#}"); Vec::new() });
    for org in orgs.iter().filter(|org| !is_personal_org(&org.id)) {
        if let Err(error) = make_home(org) { tracing::warn!("[Orgs] The folder of {} was not made: {error:#}", org.id); }
    }
}
