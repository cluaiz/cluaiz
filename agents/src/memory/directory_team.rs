//! The teams of an organisation: a file each, `organisations/<org id>/teams/<team id>/team.json`.
//!
//! That file is the only place that says who is in a team and which projects it works on. `Org::teams` holds
//! what was read of it. `org.json` keeps one number, `teams_version`, that changes with every team: while it is
//! the same, the teams in memory are used and no team file is read, also after another Engine on the same
//! store changed one.

use super::*;
use std::collections::HashMap;

pub(super) const KIND: &str = "team";
const TEAM: &str = "team_";
const FILE: &str = "team.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// What the team is for, in its own words
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task: String,
    /// The user who leads it; one of `users`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
    /// Users of the organisation, its owner too
    #[serde(default)]
    pub users: Vec<String>,
    /// The projects it works on, each open to all its users; none, one or several
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub created: String,
    /// Fields of a later version, kept as they are
    #[serde(flatten, serialize_with = "cluaiz_core::later::write")]
    pub later: cluaiz_core::Later,
}

impl Team {
    /// The id is made here once and never given again: what a deleted team was named in stays closed
    pub fn new(name: String) -> Self {
        Self { id: new_id(TEAM), name, created: now(), ..Default::default() }
    }

    /// Takes a user out; a team whose lead goes has none until another is named
    pub fn drop_user(&mut self, user: &str) {
        self.users.retain(|one| one != user);
        self.lead.take_if(|lead| lead == user);
    }
}

/// Whether an id in a list of members is a team's. No user gets such an id
pub fn is_team(id: &str) -> bool {
    id.starts_with(TEAM)
}

type Known = HashMap<(PathBuf, String), (u64, Vec<Team>)>;
static KNOWN: std::sync::LazyLock<std::sync::Mutex<Known>> = std::sync::LazyLock::new(Default::default);

fn known() -> std::sync::MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(|error| error.into_inner())
}

fn key(org: &str) -> (PathBuf, String) {
    (root(), org.to_string())
}

/// The team files of an organisation as they are on disk: id and text
fn files(org: &str) -> Result<Vec<(String, String)>> {
    let Some(dir) = org_home(org).map(|home| home.join("teams")) else { return Ok(Vec::new()) };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut rows = Vec::new();
    for entry in entries {
        let entry = entry?;
        match std::fs::read_to_string(entry.path().join(FILE)) {
            Ok(text) => rows.push((entry.file_name().to_string_lossy().into_owned(), text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(rows)
}

/// Puts its teams into an organisation that was read. A team that cannot be read opens nothing and is named
pub(super) fn fill(org: &mut Org) -> Result<()> {
    if is_personal_org(&org.id) { return Ok(()); }
    if let Some((_, teams)) = known().get(&key(&org.id)).filter(|(version, _)| *version == org.teams_version) {
        org.teams.clone_from(teams);
        return Ok(());
    }
    let rows = if org.teams_version == 0 { Vec::new() }
        else if records::default_files_primary()? { files(&org.id)? }
        else { records::list_prefix_for_org(KIND, TEAM, &org.id)? };
    let mut teams: Vec<Team> = rows.iter().filter_map(|(id, body)| unreadable::parse::<Team>(KIND, id, body.as_bytes()).ok().filter(|team| team.id == *id)).collect();
    teams.sort_by(|a, b| (&a.created, &a.id).cmp(&(&b.created, &b.id)));
    known().insert(key(&org.id), (org.teams_version, teams.clone()));
    org.teams = teams;
    Ok(())
}

/// Writes the teams that differ from those saved now, before `org.json` gets the new number
pub(super) fn save(org: &mut Org, before: &[Team]) -> Result<()> {
    if org.teams == before { return Ok(()); }
    known().remove(&key(&org.id));
    for team in org.teams.iter().filter(|team| !before.contains(team)) {
        anyhow::ensure!(valid_id(&team.id) && is_team(&team.id), "not a team id: {}", team.id);
        let home = team_home(&org.id, &team.id).context("A personal organisation has no teams")?;
        records::put(KIND, &team.id, &org.id, &saved(|| serde_json::to_string(team))?)?;
        home::make_agents(&home)?;
        write_json(&home.join(FILE), team)?;
    }
    for gone in before.iter().filter(|old| !org.teams.iter().any(|team| team.id == old.id)) {
        let home = team_home(&org.id, &gone.id).context("A personal organisation has no teams")?;
        records::delete(KIND, &gone.id)?;
        if home.exists() { std::fs::remove_dir_all(home)?; }
    }
    org.teams_version += 1;
    Ok(())
}

pub(super) fn forget(org: &str) {
    known().remove(&key(org));
}

/// Team files of every organisation, for a copy of the whole store
pub(super) fn native() -> Result<Vec<(String, String, String)>> {
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(homes_root()).into_iter().flatten() {
        let org = entry?.file_name().to_string_lossy().into_owned();
        rows.extend(files(&org)?.into_iter().map(|(id, body)| (id, org.clone(), body)));
    }
    rows.sort();
    Ok(rows)
}

/// Writes one team file of a copy; its organisation is there already
pub(super) fn merge(id: &str, org: &str, body: &str) -> Result<()> {
    anyhow::ensure!(is_team(id) && serde_json::from_str::<Team>(body)?.id == id, "Native team identity mismatch");
    anyhow::ensure!(org_dir(org).join("org.json").is_file(), "The organisation of team {id} is not here");
    let home = team_home(org, id).context("A personal organisation has no teams")?;
    home::make_agents(&home)?;
    write_native_json(&home.join(FILE), body)?;
    forget(org);
    Ok(())
}
