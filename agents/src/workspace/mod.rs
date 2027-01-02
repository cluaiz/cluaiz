//! A project's agent files, found the way the published tools lay them out, and one index of them.
//!
//! What a chat gets of these is set in `config/agent_files.json` (`cluaiz_core::agent_files`).
//!
//! - **Instructions**: `<CLUAIZ_HOME>/CLUAIZ.md` for every chat, then for each
//!   folder from the repository root down to the working folder its `.agents/AGENTS.md` (or the
//!   older `.agent/AGENTS.md`) and its own `AGENTS.md` (or `CLAUDE.md` / `GEMINI.md`, for a project
//!   set up for those tools). A nearer file is more specific.
//! - **Rules** `rules/*.md` and **skills** `skills/<name>/SKILL.md`
//!   in each `.agents/` (and `.agent/`) folder from the working folder up to the repository root,
//!   then the Personal folder's `<CLUAIZ_HOME>/workspace/.agents/` (skills also in `<CLUAIZ_HOME>/tools/skills/`). A nearer
//!   item hides a farther one of the same name.
//! - In a chat of an **organisation** nothing of Personal is read. In its place come the `.agents/` of the
//!   organisation, of the teams the chat or project is for, and the user's own there (`homes.rs`).
//! - **Agents** `agents/<id>/AGENT.md` in the same folders: kept definitions, listed for the user.
//! - **Memory** `memory/*.md` in the project's `.agents/` folders: facts the model saved with
//!   `remember` and the user confirmed (`memory.rs`). Only the live ones are in the index; a
//!   replaced fact stays on disk, marked `superseded`.
//!
//! Every item has a name and a description, from its front matter (`name`, `description`), else
//! from its file name and first heading. A rule's `trigger` is `always_on` (the default),
//! `model_decision`, `glob` (with `globs`) or `manual`, as in Antigravity. The index is built from
//! the files each time; nobody writes or maintains it.

pub mod artifacts;
pub mod homes;
mod instructions;
pub mod matching;
pub mod memory;
pub mod org_end;
pub mod projects;
pub mod record_copy;
mod prompt;
pub mod source_call;
mod source_text;
pub mod sources;

pub use instructions::{Instruction, BUDGET};
pub use memory::{FORGET, REMEMBER};
pub use prompt::{budget_for, Part, Placement, WorkspacePrompt, READ_ITEM};

use std::path::{Path, PathBuf};

use cluaiz_core::{Loads, SkillMode};

/// The folders of agent files in a project folder, the published name first
const AGENT_FOLDERS: [&str; 2] = [".agents", ".agent"];
/// Most characters of a description kept in the index
const DESCRIPTION_CHARS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rule,
    Skill,
    /// A fact of the project's memory
    Memory,
    /// A saved website (`sources.rs`)
    Website,
    /// A saved external API (`sources.rs`)
    Api,
}

impl Kind {
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Rule => "rules",
            Kind::Skill => "skills",
            Kind::Memory => "memory",
            Kind::Website => "websites",
            Kind::Api => "apis",
        }
    }

    /// As the index and `read_item` name it
    pub fn name(self) -> &'static str {
        match self {
            Kind::Rule => "rule",
            Kind::Skill => "skill",
            Kind::Memory => "memory",
            Kind::Website => "website",
            Kind::Api => "api",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Kind::Rule, Kind::Skill, Kind::Memory, Kind::Website, Kind::Api].into_iter().find(|kind| kind.name().eq_ignore_ascii_case(value.trim()))
    }
}

/// When a rule applies (Antigravity's activation modes)
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Its text is always in the prompt
    AlwaysOn,
    /// Only its name and description are shown; the model reads it when the task fits
    ModelDecision,
    /// It applies when a file matching `globs` is worked on
    Glob,
    /// Only when the user names it
    Manual,
}

impl Trigger {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "always_on" | "always" => Some(Trigger::AlwaysOn),
            "model_decision" => Some(Trigger::ModelDecision),
            "glob" => Some(Trigger::Glob),
            "manual" => Some(Trigger::Manual),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    pub description: String,
    /// The file to read: the rule file, or the skill's SKILL.md
    pub path: PathBuf,
    /// Where it was found, as shown to the user: `.agents/rules`, `web/.agents/skills`, `~/.cluaiz/workspace/.agents/rules`
    pub source: String,
    /// Rules, and `manual` for a skill the settings keep for when it is named
    pub trigger: Option<Trigger>,
    /// Rules with trigger glob: the file patterns
    pub globs: Vec<String>,
    /// Memory only: the fact that replaced this one (it is then no longer in the index)
    pub superseded_by: Option<String>,
    /// Skills only: the `triggers` of the tool package the skill belongs to, for matching
    pub triggers: Vec<String>,
    #[serde(skip)]
    pub(crate) record: Option<(String, String)>,
}

impl Item {
    /// The item's text, without its front matter
    pub fn body(&self) -> Result<String, String> {
        let text = self.text()?;
        Ok(split_front_matter(&text).1)
    }

    pub(crate) fn text(&self) -> Result<String, String> {
        if let Some((id, org)) = &self.record {
            return crate::memory::backends::records::get_for_org("project_memory", id, org).map_err(|error| error.to_string())?.ok_or_else(|| "Project memory item no longer exists".into());
        }
        std::fs::read_to_string(&self.path).map_err(|error| format!("{}: {error}", self.path.display()))
    }

    /// A skill's folder (its SKILL.md and the files it refers to); for others the file's folder
    pub fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }
}

/// An `AGENT.md` in an `.agents/agents/` folder
pub struct AgentFile {
    pub id: String,
    pub def: crate::memory::agents::AgentDef,
    pub path: PathBuf,
    pub source: String,
}

impl AgentFile {
    /// As an agent of a chat, which is called by its id; the name people know it by goes into what is said of it
    pub fn for_chat(&self) -> crate::memory::agents::AgentDef {
        let mut def = self.def.clone();
        if !def.name.is_empty() && def.name != self.id {
            def.description = [def.name.as_str(), def.description.as_str()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(": ");
        }
        def.name = self.id.clone();
        def
    }
}

/// The agents kept in one `.agents/` folder; one that cannot be read is named in `problems`
fn agent_files(agents: &Path, source: &str, problems: &mut Vec<String>) -> Vec<AgentFile> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(agents.join("agents")).into_iter().flatten().flatten() {
        let path = entry.path().join("AGENT.md");
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        match crate::memory::agents::parse_kept(&text) {
            Ok(def) => found.push(AgentFile { id: entry.file_name().to_string_lossy().into_owned(), def, path, source: format!("{source}/agents") }),
            Err(error) => problems.push(format!("{} is not used: {error:#}", path.display())),
        }
    }
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// Everything found for work in one folder
#[derive(Default)]
pub struct Workspace {
    /// The repository root (the folder with `.git`), else the working folder
    pub root: PathBuf,
    pub instructions: Vec<Instruction>,
    pub rules: Vec<Item>,
    pub skills: Vec<Item>,
    /// The project's memory, live and replaced facts
    pub memory: Vec<Item>,
    /// Kept definitions of agents: the folder's name (the id), what its `AGENT.md` says, where it is
    pub agents: Vec<AgentFile>,
    /// Saved websites and external APIs: knowledge, listed apart from the items above
    pub sources: sources::Sources,
    /// Files that could not be used as they are, and why
    pub problems: Vec<String>,
    pub memory_error: Option<String>,
    /// Project id resolved from the scanned directory before repository-root normalization.
    pub memory_project: Option<String>,
    pub scan_dir: Option<PathBuf>,
    pub project_home: Option<PathBuf>,
    pub cluaiz_home: Option<PathBuf>,
    /// Share of the room for instructions kept for the global file
    pub global_room_pct: u8,
}

/// Where to look besides the project
#[derive(Clone, Copy, Default)]
pub struct Homes<'a> {
    /// `<CLUAIZ_HOME>`: its CLUAIZ.md and `tools/skills/`
    pub cluaiz: Option<&'a Path>,
    /// The Personal folder, `<CLUAIZ_HOME>/workspace`: its `.agents/` files are used as the settings say
    pub personal: Option<&'a Path>,
    /// A linked project's own folder in the workspace: its `.agents/` is the nearest
    pub project: Option<&'a Path>,
    /// Of a chat of an organisation, nearest first; then `personal` is None
    pub org: &'a [homes::Layer],
}

impl Workspace {
    /// Reads the agent files for work in `dir`. `installed` are the ids of skills installed from
    /// the registry (already offered with the installed tools, so not listed again).
    pub fn scan(dir: &Path, homes: Homes, installed: &[String]) -> Self {
        Self::scan_with(dir, homes, installed, &Loads::all())
    }

    /// [`Workspace::scan`] of only the files the settings give to this chat
    pub fn scan_with(dir: &Path, homes: Homes, installed: &[String], loads: &Loads) -> Self {
        let _guard = projects::lock();
        Self::scan_inner(dir, homes, installed, loads)
    }

    pub(super) fn scan_inner(dir: &Path, homes: Homes, installed: &[String], loads: &Loads) -> Self {
        let (root, folders) = agent_folders(dir, homes.cluaiz);
        let mut workspace = Workspace { root: root.to_path_buf(), scan_dir: Some(dir.to_path_buf()), project_home: homes.project.map(Path::to_path_buf), cluaiz_home: homes.cluaiz.map(Path::to_path_buf), global_room_pct: loads.global_room_pct, ..Default::default() };
        workspace.instructions = instructions::load(dir, homes, loads, usize::MAX, &mut workspace.problems);
        if let Some(project) = homes.project.filter(|_| loads.project.instructions) {
            let path = project.join(".agents").join("AGENTS.md");
            if let Ok(text) = std::fs::read_to_string(&path) {
                let text = split_front_matter(&text).1;
                if !text.is_empty() && !workspace.instructions.iter().any(|i| same_file(&i.path, &path)) {
                    let total = text.chars().count();
                    workspace.instructions.push(Instruction { label: "project .agents/AGENTS.md".into(), path, text, total });
                }
            }
        }

        // Nearest first: the linked project's own folder, the working folder up to the root, then
        // the Personal folder
        let mut places: Vec<(PathBuf, String)> = Vec::new();
        if let Some(project) = homes.project {
            places.push((project.join(".agents"), "project .agents".into()));
        }
        for folder in folders.iter().rev() {
            for name in AGENT_FOLDERS {
                let relative = folder.strip_prefix(root).unwrap_or(folder).join(name);
                places.push((folder.join(name), relative.display().to_string().replace('\\', "/")));
            }
        }
        for layer in homes.org {
            places.push((layer.folder.join(".agents"), format!("{} .agents", layer.label)));
        }
        if let Some(personal) = homes.personal {
            places.push((personal.join(".agents"), "~/.cluaiz/workspace/.agents".into()));
        }
        let mut agent_places: Vec<&PathBuf> = Vec::new();
        for (place, label) in &places {
            if agent_places.iter().any(|done| same_file(done, place)) { continue; }
            agent_places.push(place);
            workspace.agents.extend(agent_files(place, label, &mut workspace.problems));
        }
        for kind in [Kind::Rule, Kind::Skill, Kind::Memory] {
            let mut found: Vec<Item> = Vec::new();
            let mut seen: Vec<PathBuf> = Vec::new();
            let mut kind_places: Vec<(PathBuf, String)> =
                places.iter().map(|(dir, label)| (dir.join(kind.folder()), format!("{label}/{}", kind.folder()))).collect();
            if kind == Kind::Skill {
                if let Some(cluaiz) = homes.cluaiz {
                    // Before the Personal skills, as it was before the index existed
                    let at = kind_places.len() - usize::from(homes.personal.is_some());
                    kind_places.insert(at, (cluaiz.join("tools").join("skills"), "~/.cluaiz/tools/skills".into()));
                    // A plugin or MCP package's own SKILL.md says how to use its functions
                    kind_places.insert(at + 1, (cluaiz.join("tools").join("plugins"), "~/.cluaiz/tools/plugins".into()));
                    kind_places.insert(at + 2, (cluaiz.join("tools").join("mcp"), "~/.cluaiz/tools/mcp".into()));
                }
            }
            for (place, source) in kind_places {
                // Memory belongs to the project, not to the Personal folder
                if kind == Kind::Memory && source.starts_with('~') {
                    continue;
                }
                let from = if source.starts_with("~/.cluaiz/workspace/") { loads.personal } else { loads.project };
                let wanted = match kind {
                    Kind::Rule => from.rules,
                    Kind::Skill => from.skills || source.starts_with("~/.cluaiz/tools/"),
                    _ => true,
                };
                if !wanted || seen.iter().any(|done| same_file(done, &place)) {
                    continue;
                }
                seen.push(place.clone());
                let skip_installed = source == "~/.cluaiz/tools/skills";
                for item in read_items(kind, &place, &source, &mut workspace.problems) {
                    let folder = item.folder().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if skip_installed && installed.contains(&folder) {
                        continue;
                    }
                    if !found.iter().any(|other| other.name.eq_ignore_ascii_case(&item.name)) {
                        found.push(item);
                    }
                }
            }
            match kind {
                Kind::Rule => workspace.rules = found,
                Kind::Skill => {
                    found.retain(|skill| loads.skill(&skill.name) != SkillMode::Off);
                    for skill in found.iter_mut().filter(|skill| loads.skill(&skill.name) == SkillMode::Named) {
                        skill.trigger = Some(Trigger::Manual);
                    }
                    workspace.skills = found;
                }
                Kind::Memory => workspace.memory = found,
                Kind::Website | Kind::Api => {}
            }
        }
        // A database holds the facts of the folder itself; those of the layers are read from their files
        let layered: Vec<Item> = workspace.memory.iter().filter(|fact| homes.org.iter().any(|layer| fact.path.starts_with(&layer.folder) && !same_file(&layer.folder, dir))).cloned().collect();
        let loaded = memory::load(&mut workspace, dir);
        for fact in layered {
            if !workspace.memory.iter().any(|known| known.name.eq_ignore_ascii_case(&fact.name)) { workspace.memory.push(fact); }
        }
        if let Err(error) = loaded {
            workspace.memory.clear();
            workspace.problems.push(format!("Project memory store: {error}"));
            workspace.memory_error = Some(error);
        }
        workspace
    }

    /// [`Workspace::scan`] with the user's homes: the Cluaiz home (`~/.cluaiz/CLUAIZ.md`, its
    /// installed skills) and the Personal folder (`<CLUAIZ_HOME>/workspace/.agents/`), as
    /// `config/agent_files.json` says. A file with a mistake is named in `problems` and the defaults
    /// are used. For the local owner; a request of someone else uses [`Workspace::for_folder_as`].
    pub fn for_folder(dir: &Path, installed: &[String]) -> Self {
        Self::for_folder_as(dir, installed, crate::memory::directory::LOCAL_USER)
    }

    /// [`Workspace::for_folder`] for `user`, who gets a project's sources only as a member of its
    /// organisation (`sources::may_read`)
    pub fn for_folder_as(dir: &Path, installed: &[String], user: &str) -> Self {
        let env = cluaiz_core::EnvironmentManager::current();
        let (cluaiz, personal) = (env.global_dir.clone(), env.default_workspace_dir());
        let current = crate::ToolsEngine::current_project();
        let project = current.as_ref().and_then(|p| p.agents_home.clone());
        let (files, problem) = match cluaiz_core::AgentFiles::load() {
            Ok(files) => (files, None),
            Err(error) => (Default::default(), Some(format!("{error}; the defaults are used"))),
        };
        let project_id = (!no_project(dir, Some(&cluaiz))).then(|| project_id(dir).unwrap_or_default());
        let loads = files.for_chat(project_id.as_deref());
        let org = project_id.as_deref().map(find_project_org).transpose().and_then(|org| match org.flatten() {
            Some(org) => homes::layers(&org, project_id.as_deref(), current.as_ref().map_or(&[], |p| &p.teams), user).map_err(|error| format!("{error:#}")),
            None => Ok(None),
        });
        let (org, unread) = match org { Ok(org) => (org, None), Err(error) => (None, Some(format!("The organisation's files are not used: {error}"))) };
        let layers = org.as_ref().map_or(&[][..], |(_, layers)| layers);
        // A folder of an organisation never falls back to Personal, also when the organisation cannot be read
        let homes = Homes { cluaiz: Some(&cluaiz), personal: Some(&*personal).filter(|_| org.is_none() && homes::base_of(dir).is_none()), project: project.as_deref(), org: layers };
        let mut loads = loads;
        if homes.personal.is_none() { loads.sources.personal = false; }
        let mut workspace = Self::scan_with(dir, homes, installed, &loads);
        workspace.problems.extend(problem.into_iter().chain(unread));
        workspace.sources = sources::Sources::of(&workspace.root, dir, &personal, &loads.sources, user, &mut workspace.problems);
        workspace
    }

    /// Every rule, skill and live memory fact: the index the model and the user see
    pub fn index(&self) -> impl Iterator<Item = &Item> {
        self.rules.iter().chain(&self.skills).chain(self.memory.iter().filter(|fact| fact.superseded_by.is_none()))
    }

    /// An item by name (any case), of one kind or any
    pub fn find(&self, name: &str, kind: Option<Kind>) -> Option<&Item> {
        let name = name.trim().trim_start_matches('/');
        self.index().find(|item| kind.is_none_or(|kind| item.kind == kind) && item.name.eq_ignore_ascii_case(name))
    }
}

/// Folders inside `rules/` and `skills/` that group files are read this deep
const GROUP_DEPTH: usize = 4;

/// The items of one kind in one folder and the folders that group them, sorted by path
fn read_items(kind: Kind, place: &Path, source: &str, problems: &mut Vec<String>) -> Vec<Item> {
    let mut files = Vec::new();
    item_files(kind, place, GROUP_DEPTH, &mut files);
    files.sort();
    files.into_iter().filter_map(|file| read_item(kind, &file, source, problems)).collect()
}

/// A folder with a SKILL.md is one skill: what is inside belongs to it and is not searched. Links to
/// folders are not followed into, so a link back up never loops.
fn item_files(kind: Kind, place: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(place) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let file = if kind == Kind::Skill { path.join("SKILL.md") } else { path.clone() };
        if file.is_file() {
            if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md")) {
                files.push(file);
            }
        } else if depth > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            item_files(kind, &path, depth - 1, files);
        }
    }
}

fn read_item(kind: Kind, file: &Path, source: &str, problems: &mut Vec<String>) -> Option<Item> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) => {
            problems.push(format!("{} is not used: {error}", file.display()));
            return None;
        }
    };
    item_text(kind, file, source, problems, &text)
}

fn item_text(kind: Kind, file: &Path, source: &str, problems: &mut Vec<String>, text: &str) -> Option<Item> {
    let (front, body) = split_front_matter(text);
    let field = |key: &str| front.get(key).and_then(serde_yaml::Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
    // A skill is named after its folder, a rule after its file
    let stem = match kind {
        Kind::Skill => file.parent().and_then(Path::file_name),
        _ => file.file_stem(),
    }
    .map(|n| n.to_string_lossy().to_string())
    .unwrap_or_default();
    let name = field("name").unwrap_or(stem);
    let description = field("description").unwrap_or_else(|| first_line(&body));
    let description: String = description.chars().take(DESCRIPTION_CHARS).collect();

    let superseded_by = match kind {
        Kind::Memory => field("superseded_by").or_else(|| (field("status").as_deref() == Some("superseded")).then(String::new)),
        _ => None,
    };
    let (mut trigger, mut globs) = (None, Vec::new());
    if kind == Kind::Rule {
        trigger = Some(match field("trigger") {
            None => Trigger::AlwaysOn,
            Some(value) => Trigger::parse(&value).unwrap_or_else(|| {
                problems.push(format!(
                    "{}: trigger \"{value}\" is not always_on, model_decision, glob or manual; it is used as always_on",
                    file.display()
                ));
                Trigger::AlwaysOn
            }),
        });
        globs = match front.get("globs").or_else(|| front.get("glob")) {
            Some(serde_yaml::Value::Sequence(list)) => list.iter().filter_map(serde_yaml::Value::as_str).map(|g| g.trim().to_owned()).collect(),
            Some(serde_yaml::Value::String(list)) => list.split(',').map(|g| g.trim().to_owned()).collect(),
            _ => Vec::new(),
        };
        globs.retain(|g| !g.is_empty());
        if trigger == Some(Trigger::Glob) && globs.is_empty() {
            problems.push(format!("{}: trigger glob has no globs; it is used as model_decision", file.display()));
            trigger = Some(Trigger::ModelDecision);
        }
        if trigger == Some(Trigger::ModelDecision) && field("description").is_none() {
            problems.push(format!("{}: a model_decision rule needs a description; its first line is shown instead", file.display()));
        }
    }
    let triggers = if kind == Kind::Skill { package_triggers(file) } else { Vec::new() };
    Some(Item { kind, name, description, path: file.to_path_buf(), source: source.to_owned(), trigger, globs, superseded_by, triggers, record: None })
}

/// The `triggers` in the `package.json` next to a skill file: a list, or `{"semantic": [...]}`
fn package_triggers(file: &Path) -> Vec<String> {
    let Some(text) = file.parent().and_then(|dir| std::fs::read_to_string(dir.join("package.json")).ok()) else { return Vec::new() };
    let Ok(package) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let triggers = package.get("triggers");
    let list = triggers.and_then(|t| t.as_array()).or_else(|| triggers.and_then(|t| t.get("semantic")).and_then(|t| t.as_array()));
    list.map(|list| list.iter().filter_map(|t| t.as_str()).map(str::to_owned).collect()).unwrap_or_default()
}

/// `---` YAML front matter (empty when there is none or it does not parse) and the text under it
pub fn split_front_matter(text: &str) -> (serde_yaml::Mapping, String) {
    let text = text.replace("\r\n", "\n");
    let text = text.trim_start_matches('\u{feff}');
    if let Some(rest) = text.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---") {
            let after = &rest[end + 4..];
            // The closing line is `---` alone
            if after.is_empty() || after.starts_with('\n') {
                let front = serde_yaml::from_str::<serde_yaml::Mapping>(&rest[..end]).unwrap_or_default();
                return (front, after.trim().to_string());
            }
        }
    }
    (serde_yaml::Mapping::new(), text.trim().to_string())
}

/// The first heading or line of a text, without Markdown marks
fn first_line(body: &str) -> String {
    body.lines()
        .map(|line| line.trim().trim_start_matches('#').trim().trim_start_matches('>').trim())
        .find(|line| !line.is_empty() && !line.starts_with("```"))
        .unwrap_or_default()
        .to_string()
}

/// The repository root (the folder with `.git`) and the folders from it down to `dir`, root first;
/// outside a repository only `dir`, so files of unrelated parent folders (the home folder) are
/// never read
pub fn project_folders(dir: &Path) -> (&Path, Vec<&Path>) {
    let root = dir.ancestors().find(|folder| folder.join(".git").exists()).unwrap_or(dir);
    let mut folders: Vec<&Path> = dir.ancestors().take_while(|folder| *folder != root).collect();
    folders.push(root);
    folders.reverse();
    (root, folders)
}

/// [`project_folders`] for the agent files of `dir`. The Cluaiz home and its default workspace are
/// folders nobody chose as a project (`EnvironmentManager::is_unchosen_workspace`): they are their
/// own root, so a home that sits inside a repository (a test home under a checkout, a home folder
/// kept in git) never brings that repository's AGENTS.md and `.agents/` into every chat
fn agent_folders<'a>(dir: &'a Path, cluaiz_home: Option<&Path>) -> (&'a Path, Vec<&'a Path>) {
    if no_project(dir, cluaiz_home) {
        return (dir, vec![dir]);
    }
    let (root, folders) = project_folders(dir);
    // A folder of an organisation: a repository that holds the whole home says nothing about it
    match homes::base_of(dir).and_then(|base| dir.ancestors().find(|folder| same_file(folder, &base))).filter(|base| base.starts_with(root)) {
        Some(base) => (base, folders.into_iter().filter(|folder| folder.starts_with(base)).collect()),
        None => (root, folders),
    }
}

/// Whether work in `dir` is a chat with no project
fn no_project(dir: &Path, cluaiz_home: Option<&Path>) -> bool {
    cluaiz_home.is_some_and(|home| {
        let env = cluaiz_core::EnvironmentManager {
            mode: cluaiz_core::EnvironmentMode::Installed,
            local_dir: home.to_path_buf(),
            global_dir: home.to_path_buf(),
        };
        env.is_unchosen_workspace(dir)
    })
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Current project folder with the existing operation lock held until dropped.
pub struct ProjectOperation {
    pub id: Option<String>,
    /// The folder of the user's files: a linked project's own folder
    pub root: PathBuf,
    /// The folder that holds the project's `.agents`: the workspace folder of a linked project,
    /// so nothing of Cluaiz is written into the user's folder
    pub agents: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

pub fn project_operation(project: &str) -> Result<ProjectOperation, String> {
    let guard = projects::lock();
    let projects = projects::Projects::shared();
    let path = Path::new(project);
    let found = if path.is_absolute() {
        match homes::id_of(path).map(|id| homes::get(&id)).transpose().map_err(|error| error.to_string())?.flatten() {
            Some(home) => Some(home),
            None => projects.local().into_iter().find(|found| same_file(&found.work_dir, path)),
        }
    } else {
        match projects.local().into_iter().find(|found| found.project.id == project) { Some(found) => Some(found), None => projects.get_inner(project).map_err(|error| error.to_string())? }
    };
    match found {
        Some(found) => Ok(ProjectOperation { id: Some(found.project.id), root: found.work_dir, agents: found.folder, _guard: guard }),
        None if path.is_absolute() => Ok(ProjectOperation { id: None, root: path.to_path_buf(), agents: path.to_path_buf(), _guard: guard }),
        None => Err(format!("No project with id {project}")),
    }
}

/// Stable record scope of a registered project, or the existing workspace-root stem.
pub fn project_id(dir: &Path) -> Result<String, String> {
    let _guard = projects::lock();
    let home = cluaiz_core::EnvironmentManager::current().global_dir;
    memory::project_id(dir, agent_folders(dir, Some(&home)).0)
}

/// The organisation of a record scope: the project's; a folder that is no project is the machine's
/// own user's. It says where a record goes, not who may have it: that is [`project_role`].
pub fn project_org(id: &str) -> Result<String, String> {
    use crate::memory::directory::{personal_org, LOCAL_USER};
    Ok(find_project_org(id)?.unwrap_or_else(|| personal_org(LOCAL_USER)))
}

/// The role `user` has in the project of a record scope (`directory::role`). A folder that is no
/// project, or a project that is not known, is for the machine's own user alone.
pub fn project_role(user: &str, id: &str) -> anyhow::Result<Option<String>> {
    match projects::Projects::shared().get_inner(id)? {
        Some(found) => found.project.role(user),
        None => Ok((user == crate::memory::directory::LOCAL_USER).then(|| "owner".into())),
    }
}

/// The role `user` has in the project of a chat of `org`: None when there is no such project in that
/// organisation (an id can be only a name), Some(None) when the user may not open it. Takes no lock.
pub(crate) fn role_in_project(id: &str, org: &str, user: &str) -> anyhow::Result<Option<Option<String>>> {
    let found = find_project(id).map_err(anyhow::Error::msg)?;
    found.filter(|found| found.project.org() == org).map(|found| found.project.role(user)).transpose()
}

/// Whether `user` may put a chat into this project. An id that no project has is only a name, and free.
pub fn may_name_project(user: &str, id: &str) -> anyhow::Result<bool> {
    match find_project(id).map_err(anyhow::Error::msg)? {
        Some(found) => Ok(found.project.role(user)?.is_some()),
        None => Ok(true),
    }
}

/// The organisation of a project
pub(crate) fn find_project_org(id: &str) -> Result<Option<String>, String> {
    Ok(find_project(id)?.map(|found| found.project.org()))
}

/// Takes no lock, since a [`ProjectOperation`] may be held.
fn find_project(id: &str) -> Result<Option<projects::Found>, String> {
    let projects = projects::Projects::shared();
    // While the store is away a write still waits in the outbox: this machine's copy says where it goes
    let find = || projects.get_inner(id).or_else(|error| match projects.local().into_iter().find(|found| found.project.id == id) {
        Some(found) => Ok(Some(found)),
        None => Err(format!("{error:#}")),
    });
    // A folder that is renamed while the list is read is missing for that moment
    match find()? { None if !id.starts_with(memory::FOLDER) => find(), found => Ok(found) }
}

/// The organisation a new chat of `user` goes to: its project's while the user is in that one, else the
/// one the user has open
pub fn org_for_new(user: &str, project: Option<&str>) -> anyhow::Result<String> {
    use crate::memory::directory;
    if let Some(found) = project.map(|id| projects::Projects::shared().get(id)).transpose()?.flatten() {
        let org = found.project.org();
        if directory::org(&org)?.is_some_and(|o| o.role_of(user).is_some() && o.deleting_after.is_none()) { return Ok(org); }
    }
    directory::working_org(user)
}

#[cfg(test)]
mod tests;
