//! Automation files of a project and what the user decided about them
//! (docs/automation/file.md#where-automations-are-kept). Automations live only in projects.

use crate::format::{parse_text, Format};
use crate::journal::Paths;
use crate::problem::Problem;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
pub(crate) static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Hold across compound checks and writes; call only the `_inner` helpers while held.
pub fn lock() -> std::sync::MutexGuard<'static, ()> { WRITING.lock().unwrap_or_else(|error| error.into_inner()) }

/// An automation file as it is on disk
#[derive(Debug, Clone)]
pub struct AutomationFile {
    pub name: String,
    pub path: PathBuf,
    pub format: Format,
    pub text: String,
    /// The parsed automation, or why it does not parse
    pub automation: Result<Value, Problem>,
    pub modified: Option<std::time::SystemTime>,
}

/// The automations of one project: `<agents>/.agents/automations/<name>.yaml` (or `.json`), where
/// `agents` is the project folder, or the workspace folder of a linked project
pub struct Store {
    /// The project folder; its text is the `project` of its automations and their runs
    pub project: PathBuf,
    /// The folder that holds `.agents/automations`
    pub agents: PathBuf,
    pub paths: Paths,
    pub project_id: Option<String>,
}

impl Store {
    pub fn new(paths: Paths, project: &Path) -> std::io::Result<Self> {
        // One spelling per folder: a Windows path made canonical (`\\?\C:\…`) is the same project
        let text = project.display().to_string();
        let project = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
        let bound = paths.0.project_folder(&project.to_string_lossy())?;
        Ok(Self { project: bound.root.clone(), agents: bound.agents.clone(), project_id: bound.id.clone(), paths })
    }

    /// The project, as runs and state name it
    pub fn project_text(&self) -> String {
        self.project.display().to_string()
    }

    pub fn scope_text(&self) -> String { self.project_id.clone().unwrap_or_else(|| self.project_text()) }

    pub fn dir(&self) -> PathBuf {
        self.agents.join(".agents").join("automations")
    }

    /// The automations of the project, by name
    pub fn list(&self) -> std::io::Result<Vec<AutomationFile>> {
        let _guard = WRITING.lock().unwrap_or_else(|error| error.into_inner());
        self.list_inner()
    }

    fn list_inner(&self) -> std::io::Result<Vec<AutomationFile>> {
        let project = self.paths.0.project_folder(&self.scope_text())?;
        let dir = project.agents.join(".agents/automations");
        if let Some(records) = self.paths.0.records(&self.scope_text(), "automation")? {
            let mut files = Vec::new();
            for (file, text) in records {
                let (format, name) = Format::of_file(&file).ok_or_else(|| std::io::Error::other("Invalid stored automation format"))?;
                if !crate::format::check::valid_name(name) { return Err(std::io::Error::other("Invalid stored automation name")); }
                files.push(AutomationFile { name: name.into(), path: dir.join(&file), format, automation: parse_text(&text, format), text, modified: None });
            }
            files.sort_by(|a, b| a.name.cmp(&b.name));
            return Ok(files);
        }
        let mut out: Vec<AutomationFile> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|entry| {
                let file_name = entry.file_name().to_string_lossy().to_string();
                let (format, name) = Format::of_file(&file_name)?;
                let text = std::fs::read_to_string(entry.path()).ok()?;
                Some(AutomationFile { name: name.to_string(), path: entry.path(), format, automation: parse_text(&text, format), text, modified: entry.metadata().and_then(|m| m.modified()).ok() })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    pub fn find(&self, name: &str) -> std::io::Result<Option<AutomationFile>> {
        let _guard = lock();
        self.find_inner(name)
    }

    pub fn find_inner(&self, name: &str) -> std::io::Result<Option<AutomationFile>> {
        Ok(self.list_inner()?.into_iter().find(|f| f.name == name))
    }

    /// Writes the text as `<name>.<format>`; another format of the same name is removed
    pub fn save(&self, name: &str, format: Format, text: &str) -> std::io::Result<PathBuf> {
        let _guard = lock();
        self.save_inner(name, format, text)
    }

    pub fn save_inner(&self, name: &str, format: Format, text: &str) -> std::io::Result<PathBuf> {
        if !crate::format::check::valid_name(name) { return Err(std::io::Error::other("Invalid automation name")); }
        let project = self.paths.0.project_folder(&self.scope_text())?;
        self.paths.0.put_record(&self.scope_text(), "automation", &format!("{name}{}", format.suffix()), text)?;
        let dir = project.agents.join(".agents/automations");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}{}", format.suffix()));
        let temporary = crate::journal::temporary_of(&path);
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, &path)?;
        for other in [".json", ".yaml", ".yml"] {
            let old = dir.join(format!("{name}{other}"));
            if other != format.suffix() { self.paths.0.delete_record(&self.scope_text(), "automation", &format!("{name}{other}"))?; }
            if old != path && old.exists() {
                std::fs::remove_file(old)?;
            }
        }
        Ok(path)
    }

    pub fn remove(&self, file: &AutomationFile) -> std::io::Result<()> {
        let _guard = lock();
        self.remove_inner(file, |path| std::fs::remove_file(path))
    }

    /// `remove_file` takes the file itself away; the records go after it, so a file that cannot be deleted
    /// leaves the automation whole
    pub fn remove_inner<E: From<std::io::Error>>(&self, file: &AutomationFile, mut remove_file: impl FnMut(&Path) -> Result<(), E>) -> Result<(), E> {
        if !crate::format::check::valid_name(&file.name) { return Err(std::io::Error::other("Invalid automation name").into()); }
        let project = self.paths.0.project_folder(&self.scope_text())?;
        for suffix in [".json", ".yaml", ".yml"] {
            let path = project.agents.join(".agents/automations").join(format!("{}{suffix}", file.name));
            if std::fs::symlink_metadata(&path).is_ok() { remove_file(&path)?; }
            self.paths.0.delete_record(&self.scope_text(), "automation", &format!("{}{suffix}", file.name))?;
        }
        Ok(())
    }

    /// What the user decided: `{ enabled, permissions, hash }`
    pub fn settings(&self, name: &str) -> std::io::Result<Value> {
        let _guard = lock();
        self.settings_inner(name)
    }

    pub fn settings_inner(&self, name: &str) -> std::io::Result<Value> {
        self.paths.read_state(&self.scope_text(), name, "settings.json")?.map(|body| serde_json::from_str(&body).map_err(std::io::Error::other)).unwrap_or_else(|| Ok(json!({ "enabled": false, "permissions": null })))
    }

    pub fn set_settings(&self, name: &str, settings: &Value) -> std::io::Result<()> {
        let _guard = lock();
        self.set_settings_inner(name, settings)
    }

    pub fn set_settings_inner(&self, name: &str, settings: &Value) -> std::io::Result<()> {
        self.paths.write_state(&self.scope_text(), name, "settings.json", &serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?)
    }

    pub fn forget(&self, name: &str) -> std::io::Result<()> {
        let _guard = lock();
        self.forget_inner(name)
    }

    pub fn forget_inner(&self, name: &str) -> std::io::Result<()> {
        if !crate::format::check::valid_name(name) { return Err(std::io::Error::other("Invalid automation name")); }
        if let Some(records) = self.paths.0.records(&self.scope_text(), "automation_run")? {
            for (key, _) in records.into_iter().filter(|(key, _)| key.starts_with(&format!("{name}/"))) { self.paths.0.delete_record(&self.scope_text(), "automation_run", &key)?; }
        } else {
            match std::fs::read_dir(self.paths.state_dir(&self.scope_text(), name)) {
                Ok(entries) => for entry in entries { let entry = entry?; if entry.file_type()?.is_file() { self.paths.0.delete_record(&self.scope_text(), "automation_run", &format!("{name}/{}", entry.file_name().to_string_lossy()))?; } },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}, Err(error) => return Err(error),
            }
        }
        match std::fs::remove_dir_all(self.paths.state_dir(&self.scope_text(), name)) { Ok(()) => Ok(()), Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()), Err(error) => Err(error) }
    }
}

/// The automation text with `permissions` written into it. JSON is written again from the value. YAML
/// keeps the text as sent, comments too: its top-level `permissions:` block is replaced, or one is
/// added at the end. Only when that does not read back as intended is the YAML written again.
pub fn with_permissions(text: &str, format: Format, automation: &Value, permissions: &Value) -> String {
    let mut updated = automation.clone();
    if let Some(map) = updated.as_object_mut() {
        map.insert("permissions".into(), permissions.clone());
    }
    if format == Format::Json {
        return serde_json::to_string_pretty(&updated).unwrap_or_else(|_| text.to_string()) + "\n";
    }
    let block = serde_yaml::to_string(&json!({ "permissions": permissions })).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let edited = match lines.iter().position(|l| l.starts_with("permissions:")) {
        // The block: its first line and the indented lines under it
        Some(start) => {
            let end = (start + 1..lines.len()).find(|&i| !lines[i].is_empty() && !lines[i].starts_with([' ', '\t'])).unwrap_or(lines.len());
            let mut out: Vec<String> = lines[..start].iter().map(|l| l.to_string()).collect();
            out.extend(block.lines().map(String::from));
            out.extend(lines[end..].iter().map(|l| l.to_string()));
            out.join("\n") + "\n"
        }
        None => format!("{}\n{block}", text.trim_end()),
    };
    match parse_text(&edited, Format::Yaml) {
        Ok(value) if value == updated => edited,
        _ => serde_yaml::to_string(&updated).unwrap_or_else(|_| text.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(test)]
    struct CheckedStore(Store);
    impl std::ops::Deref for CheckedStore { type Target = Store; fn deref(&self) -> &Store { &self.0 } }
    impl CheckedStore {
        fn list(&self) -> Vec<AutomationFile> { self.0.list().expect("automation list") }
        fn find(&self, name: &str) -> Option<AutomationFile> { self.0.find(name).expect("automation lookup") }
    }

    #[test]
    fn one_format_per_name_in_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::folder(dir.path().join("runs"));
        let store = CheckedStore(Store::new(paths, &dir.path().join("project")).expect("project scope"));
        store.save("news", Format::Json, "{\"automation\":\"cluaiz.automation/1\",\"name\":\"news\",\"steps\":[]}").unwrap();
        assert_eq!(store.find("news").unwrap().format, Format::Json);
        store.save("news", Format::Yaml, "automation: cluaiz.automation/1
name: news
steps: []
").unwrap();
        assert_eq!(store.list().len(), 1);
        assert!(dir.path().join("project/.agents/automations/news.yaml").is_file());
    }

    #[test]
    fn permissions_are_written_into_the_text() {
        let text = "# my automation\nautomation: cluaiz.automation/1\nname: n\nsteps: [{ set: {} }]\n";
        let automation = parse_text(text, Format::Yaml).unwrap();
        let out = with_permissions(text, Format::Yaml, &automation, &json!({ "tools": ["mcp:x/*"] }));
        assert!(out.starts_with("# my automation\n"), "{out}");
        assert_eq!(parse_text(&out, Format::Yaml).unwrap()["permissions"], json!({ "tools": ["mcp:x/*"] }));
        // An existing block is replaced where it is; the comments around it stay
        let text = "# top\nautomation: cluaiz.automation/1\nname: n\npermissions:\n  folders: [\"~/a\"]\n# steps follow\nsteps: [{ set: {} }]\n";
        let automation = parse_text(text, Format::Yaml).unwrap();
        let wanted = json!({ "folders": ["~/a"], "methods": ["fs.read"] });
        let out = with_permissions(text, Format::Yaml, &automation, &wanted);
        assert!(out.contains("# top") && out.contains("# steps follow"), "{out}");
        assert_eq!(parse_text(&out, Format::Yaml).unwrap()["permissions"], wanted);
    }
}
