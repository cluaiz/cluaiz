//! Which agent files a chat gets: `<CLUAIZ_HOME>/config/agent_files.json`. Three places (the global
//! `CLUAIZ.md`, the Personal folder, the open project), each with its kinds of files, a mode per
//! skill and overrides per project. The file is read for every chat, so an edit needs no restart.
//! It is its own file so that a mistake in it never touches the other settings.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    On,
    Off,
}

/// When a kind of Personal files is used
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// In every chat, projects included
    Always,
    /// Only in chats with no project
    NoProject,
    Off,
}

/// How a skill reaches the model
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillMode {
    /// Listed for the model, used when it fits the message
    Auto,
    /// Only when the user names it
    Named,
    Off,
}

/// `<CLUAIZ_HOME>/CLUAIZ.md`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlobalFile {
    pub instructions: Switch,
    /// Share of the room for instruction files kept for it, 0 to 100
    pub room_pct: u8,
}

/// `<CLUAIZ_HOME>/workspace/.agents/`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PersonalFiles {
    pub instructions: When,
    pub rules: When,
    pub skills: When,
}

/// The open project's own files
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectFiles {
    pub instructions: Switch,
    pub rules: Switch,
    pub skills: Switch,
}

/// The `sources/` folders: saved websites and external APIs (`<project folder>/sources/`, and
/// `<CLUAIZ_HOME>/workspace/sources/` for Personal)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SourceFiles {
    pub project: Switch,
    pub personal: When,
    /// Share of the room for agent files that their list may take in the prompt, 0 to 100
    pub room_pct: u8,
    /// Most pages of one website, or endpoints of one API, listed in the prompt
    pub listed: usize,
}

/// What one project changes; a field left out keeps the general value
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectOverride {
    #[serde(skip_serializing_if = "PersonalOverride::is_empty")]
    pub personal: PersonalOverride,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub skills: BTreeMap<String, SkillMode>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PersonalOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<Switch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Switch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<Switch>,
}

impl PersonalOverride {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentFiles {
    pub global: GlobalFile,
    pub personal: PersonalFiles,
    pub project: ProjectFiles,
    pub sources: SourceFiles,
    /// By skill name; a skill that is not here is `auto`
    pub skills: BTreeMap<String, SkillMode>,
    /// By project id
    pub projects: BTreeMap<String, ProjectOverride>,
}

impl Default for GlobalFile {
    fn default() -> Self {
        Self { instructions: Switch::On, room_pct: 50 }
    }
}

impl Default for PersonalFiles {
    fn default() -> Self {
        Self { instructions: When::NoProject, rules: When::NoProject, skills: When::Always }
    }
}

impl Default for ProjectFiles {
    fn default() -> Self {
        Self { instructions: Switch::On, rules: Switch::On, skills: Switch::On }
    }
}

impl Default for SourceFiles {
    fn default() -> Self {
        Self { project: Switch::On, personal: When::NoProject, room_pct: 25, listed: 20 }
    }
}

/// The kinds of files one place gives to a chat
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kinds {
    pub instructions: bool,
    pub rules: bool,
    pub skills: bool,
}

impl Kinds {
    pub const ALL: Self = Self { instructions: true, rules: true, skills: true };
}

/// Which `sources/` folders one chat gets, and how much of them its prompt lists
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceLoads {
    pub project: bool,
    pub personal: bool,
    pub room_pct: u8,
    pub listed: usize,
}

/// The settings worked out for one chat
#[derive(Debug, Clone, PartialEq)]
pub struct Loads {
    pub global: bool,
    pub global_room_pct: u8,
    pub personal: Kinds,
    pub project: Kinds,
    pub sources: SourceLoads,
    /// By skill name in lower case
    skills: BTreeMap<String, SkillMode>,
}

impl Loads {
    /// Every file of every place
    pub fn all() -> Self {
        Self { global: true, global_room_pct: GlobalFile::default().room_pct, personal: Kinds::ALL, project: Kinds::ALL, sources: AgentFiles::default().sources.for_chat(false), skills: BTreeMap::new() }
    }

    pub fn skill(&self, name: &str) -> SkillMode {
        self.skills.get(&name.to_lowercase()).copied().unwrap_or(SkillMode::Auto)
    }
}

impl SourceFiles {
    fn for_chat(&self, in_project: bool) -> SourceLoads {
        let personal = if in_project { self.personal == When::Always } else { self.personal != When::Off };
        SourceLoads { project: in_project && self.project == Switch::On, personal, room_pct: self.room_pct, listed: self.listed }
    }
}

impl AgentFiles {
    pub fn path() -> PathBuf {
        crate::EnvironmentManager::current().config_dir().join("agent_files.json")
    }

    /// The saved settings, the defaults when there is no file. Err says what is wrong in the file.
    pub fn load() -> Result<Self, String> {
        let path = Self::path();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let files: Self = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| format!("{}: {error}", path.display()))?;
        files.check().map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(files)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        crate::EnvironmentManager::current().ensure_config_dir()?;
        Ok(std::fs::write(Self::path(), serde_json::to_string_pretty(self)?)?)
    }

    /// Writes the file with its defaults when there is none, so it is there to edit
    pub fn ensure() -> anyhow::Result<()> {
        if Self::path().exists() { Ok(()) } else { Self::default().save() }
    }

    /// A partial update: only the given fields change; null takes a skill or a project out
    pub fn merged_with(&self, patch: &serde_json::Value) -> Result<Self, String> {
        fn merge(base: &mut serde_json::Value, patch: &serde_json::Value) {
            let Some(fields) = patch.as_object() else { return *base = patch.clone() };
            if !base.is_object() {
                *base = serde_json::json!({});
            }
            for (key, value) in fields {
                if value.is_null() {
                    base.as_object_mut().map(|base| base.remove(key));
                } else {
                    merge(&mut base[key.as_str()], value);
                }
            }
        }
        if !patch.is_object() {
            return Err("the patch must be an object".into());
        }
        let mut merged = serde_json::to_value(self).map_err(|error| error.to_string())?;
        merge(&mut merged, patch);
        let files: Self = serde_json::from_value(merged).map_err(|error| error.to_string())?;
        files.check()?;
        Ok(files)
    }

    fn check(&self) -> Result<(), String> {
        match (self.global.room_pct, self.sources.room_pct) {
            (101.., _) => Err("global.room_pct must be 0 to 100".into()),
            (_, 101..) => Err("sources.room_pct must be 0 to 100".into()),
            _ => Ok(()),
        }
    }

    /// What a chat gets: in the project with this id, or with no project (None)
    pub fn for_chat(&self, project: Option<&str>) -> Loads {
        let change = project.and_then(|id| self.projects.get(id)).cloned().unwrap_or_default();
        let personal = |when: When, here: Option<Switch>| match (project, here) {
            (Some(_), Some(here)) => here == Switch::On,
            (Some(_), None) => when == When::Always,
            (None, _) => when != When::Off,
        };
        let on = |switch: Switch| switch == Switch::On;
        let lower = |(name, mode): (&String, &SkillMode)| (name.to_lowercase(), *mode);
        let from_personal = Kinds {
            instructions: personal(self.personal.instructions, change.personal.instructions),
            rules: personal(self.personal.rules, change.personal.rules),
            skills: personal(self.personal.skills, change.personal.skills),
        };
        let from_project = Kinds { instructions: on(self.project.instructions), rules: on(self.project.rules), skills: on(self.project.skills) };
        Loads {
            global: on(self.global.instructions),
            global_room_pct: self.global.room_pct,
            personal: from_personal,
            // The folder of a chat with no project is the Personal one
            project: if project.is_some() { from_project } else { from_personal },
            sources: self.sources.for_chat(project.is_some()),
            skills: self.skills.iter().map(lower).chain(change.skills.iter().map(lower)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn personal_files_follow_the_chat_and_a_project_can_change_them() {
        let files = AgentFiles::default();
        assert_eq!(files.for_chat(None).personal, Kinds::ALL);
        let quiet = files.merged_with(&json!({ "personal": { "rules": "off" } })).unwrap().for_chat(None);
        assert!(!quiet.personal.rules && !quiet.project.rules && quiet.project.skills);
        let in_project = files.for_chat(Some("shop"));
        assert_eq!(in_project.personal, Kinds { instructions: false, rules: false, skills: true });
        assert!(in_project.global && in_project.project == Kinds::ALL);

        let files = files
            .merged_with(&json!({
                "personal": { "rules": "always" },
                "skills": { "Release": "named" },
                "projects": { "shop": { "personal": { "skills": "off" }, "skills": { "release": "off" } } }
            }))
            .unwrap();
        // The fields that were not given keep their values
        assert_eq!(files.personal, PersonalFiles { instructions: When::NoProject, rules: When::Always, skills: When::Always });
        let shop = files.for_chat(Some("shop"));
        assert_eq!(shop.personal, Kinds { instructions: false, rules: true, skills: false });
        assert_eq!(shop.skill("release"), SkillMode::Off);
        let other = files.for_chat(Some("blog"));
        assert!(other.personal.skills);
        assert_eq!((other.skill("RELEASE"), other.skill("deploy")), (SkillMode::Named, SkillMode::Auto));

        let files = files.merged_with(&json!({ "projects": { "shop": null }, "skills": { "Release": null } })).unwrap();
        assert!(files.projects.is_empty() && files.skills.is_empty());
    }

    #[test]
    fn sources_of_the_personal_folder_stay_out_of_projects_unless_asked_for() {
        let files = AgentFiles::default();
        assert_eq!(files.for_chat(Some("shop")).sources, SourceLoads { project: true, personal: false, room_pct: 25, listed: 20 });
        let alone = files.for_chat(None).sources;
        assert!(alone.personal && !alone.project);
        let changed = files.merged_with(&json!({ "sources": { "project": "off", "personal": "always", "listed": 5 } })).unwrap();
        assert_eq!(changed.for_chat(Some("shop")).sources, SourceLoads { project: false, personal: true, room_pct: 25, listed: 5 });
        assert!(!files.merged_with(&json!({ "sources": { "personal": "off" } })).unwrap().for_chat(None).sources.personal);
        for patch in [json!({ "sources": { "room_pct": 101 } }), json!({ "sources": { "pages": 3 } }), json!({ "sources": { "listed": -1 } })] {
            assert!(files.merged_with(&patch).is_err(), "{patch}");
        }
    }

    #[test]
    fn unknown_names_and_values_are_refused() {
        let files = AgentFiles::default();
        for patch in [json!({ "global": { "instruction": "on" } }), json!({ "skills": { "x": "sometimes" } }), json!({ "global": { "room_pct": 101 } }), json!({ "project": { "rules": "no_project" } }), json!([])] {
            assert!(files.merged_with(&patch).is_err(), "{patch}");
        }
        // A file with one field keeps the defaults of the rest
        let files: AgentFiles = serde_json::from_str(r#"{ "personal": { "skills": "off" } }"#).unwrap();
        assert_eq!(files.personal, PersonalFiles { skills: When::Off, ..Default::default() });
    }
}
