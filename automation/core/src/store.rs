//! Automation files of a project and what the user decided about them
//! (docs/automation/file.md#where-automations-are-kept). Automations live only in projects.

use crate::format::{parse_text, Format};
use crate::journal::Paths;
use crate::problem::Problem;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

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

/// The automations of one project: `<project>/.agents/automations/<name>.yaml` (or `.json`)
pub struct Store {
    /// The project folder; its text is the `project` of its automations and their runs
    pub project: PathBuf,
    pub paths: Paths,
}

impl Store {
    pub fn new(paths: Paths, project: &Path) -> Self {
        // One spelling per folder: a Windows path made canonical (`\\?\C:\…`) is the same project
        let text = project.display().to_string();
        let project = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
        Self { project, paths }
    }

    /// The project, as runs and state name it
    pub fn project_text(&self) -> String {
        self.project.display().to_string()
    }

    pub fn dir(&self) -> PathBuf {
        self.project.join(".agents").join("automations")
    }

    /// The automations of the project, by name
    pub fn list(&self) -> Vec<AutomationFile> {
        let mut out: Vec<AutomationFile> = std::fs::read_dir(self.dir())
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
        out
    }

    pub fn find(&self, name: &str) -> Option<AutomationFile> {
        self.list().into_iter().find(|f| f.name == name)
    }

    /// Writes the text as `<name>.<format>`; another format of the same name is removed
    pub fn save(&self, name: &str, format: Format, text: &str) -> std::io::Result<PathBuf> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{name}{}", format.suffix()));
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, &path)?;
        for other in [".json", ".yaml", ".yml"] {
            let old = dir.join(format!("{name}{other}"));
            if old != path && old.exists() {
                std::fs::remove_file(old)?;
            }
        }
        Ok(path)
    }

    pub fn remove(&self, file: &AutomationFile) -> std::io::Result<()> {
        std::fs::remove_file(&file.path)
    }

    fn settings_path(&self, name: &str) -> PathBuf {
        self.paths.state_dir(&self.project_text(), name).join("settings.json")
    }

    /// What the user decided: `{ enabled, permissions, hash }`
    pub fn settings(&self, name: &str) -> Value {
        crate::journal::read_json(&self.settings_path(name)).unwrap_or_else(|| json!({ "enabled": false, "permissions": null }))
    }

    pub fn set_settings(&self, name: &str, settings: &Value) -> std::io::Result<()> {
        let path = self.settings_path(name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(settings).unwrap_or_default())
    }

    pub fn forget(&self, name: &str) {
        let _ = std::fs::remove_dir_all(self.paths.state_dir(&self.project_text(), name));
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

    #[test]
    fn one_format_per_name_in_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::folder(dir.path().join("runs"));
        let store = Store::new(paths, &dir.path().join("project"));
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
