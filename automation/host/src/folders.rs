//! Where the folders of an automation lead. The user confirms a path as it is written; a link can send
//! the same text to another place later. So the place is kept with the confirmed permissions, and a run
//! may use a folder only while it still leads there. Only the user's yes (`confirmed`) writes places.

use crate::engine::expand_home;
use cluaiz_api::cep::roots;
use cluaiz_automation::permissions;
use serde_json::{json, Map, Value};
use std::path::{Component, Path, PathBuf};

/// In the confirmed permissions (never in an automation file): folder as written -> its place, `null`
/// when it could not be looked at. `PROJECT` is the project's folder.
const KEPT: &str = "folders_resolved";
const PROJECT: &str = "";

fn list(permissions: &Value) -> impl Iterator<Item = &str> {
    permissions["folders"].as_array().into_iter().flatten().filter_map(Value::as_str)
}
/// As a write resolves it: a confirmed path may not exist yet
fn place(path: &Path, project: &Path) -> Option<String> {
    roots::resolve(&path.to_string_lossy(), project, true).ok().map(|p| roots::display(&p))
}
/// The same place. Windows and macOS keep the case a folder was made with and find it in any
fn same(a: &str, b: &str) -> bool {
    a == b || (cfg!(any(windows, target_os = "macos")) && a.to_lowercase() == b.to_lowercase())
}
/// Looking at `\\host\share` connects to that host, so it waits for the user's yes
fn on_a_host(folder: &str) -> bool {
    folder.replace('\\', "/").starts_with("//") && !folder.starts_with(r"\\?\")
}
/// A link; on Windows a junction too
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}
/// The full path as the text says it, without a look at the disk
fn as_written(path: &Path) -> String {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => drop(out.pop()),
            part => out.push(part),
        }
    }
    roots::display(&out)
}

struct Folder {
    text: String,
    full: PathBuf,
    now: Option<String>,
    link: bool,
}
/// The folders of some permissions as they are on the disk at one moment
pub struct Places {
    folders: Vec<Folder>,
    project: PathBuf,
    root: Option<String>,
}

impl Places {
    /// `kept`: the confirmed permissions
    pub fn of(wanted: &Value, kept: &Value, project: &Path) -> Self {
        let look = |text: &str| {
            let known = !on_a_host(text) || kept[KEPT].get(text).is_some();
            let full = project.join(expand_home(text));
            let now = known.then(|| place(&full, project)).flatten();
            let link = known && full.ancestors().any(is_link);
            Folder { text: text.to_owned(), full, now, link }
        };
        let root = place(project, project);
        Self { folders: list(wanted).map(look).collect(), project: project.to_owned(), root }
    }

    /// The place the user confirmed for `text` is `now`
    fn holds(&self, kept: &Value, text: &str, now: &str) -> bool {
        let Some(was) = kept[text].as_str() else { return false };
        same(was, now) || (expand_home(text).is_relative() && self.renamed(kept, was, now))
    }
    /// The Engine gave the project's folder another name, and what is written relative to it went along
    fn renamed(&self, kept: &Value, was: &str, now: &str) -> bool {
        let (Some(old), Some(new)) = (kept[PROJECT].as_str(), self.root.as_deref()) else { return false };
        let below = |path: &str, root: &str| Path::new(path).strip_prefix(root).ok().map(Path::to_owned);
        Path::new(old).parent() == Path::new(new).parent()
            && !is_link(&self.project)
            && below(was, old).is_some_and(|rest| below(now, new) == Some(rest))
    }
    /// `text` leads where the user allowed it: by itself, or inside a confirmed folder that does
    fn allowed(&self, kept: &Value, text: &str, now: &str) -> bool {
        let inside = |parent: &str| {
            permissions::allows_folder(&json!({ "folders": [parent] }), text)
                && place(&self.project.join(expand_home(parent)), &self.project).is_some_and(|p| self.holds(kept, parent, &p) && Path::new(now).starts_with(p))
        };
        match kept.get(text) {
            Some(_) => self.holds(kept, text, now),
            None => kept.as_object().into_iter().flatten().any(|(parent, _)| parent != PROJECT && inside(parent)),
        }
    }
    /// What the user must be asked again, in plain words; `None` when every folder leads where they allowed it
    pub fn ask_again(&self, confirmed: &Value) -> Option<String> {
        let kept = &confirmed[KEPT];
        let mut why = Vec::new();
        for Folder { text, now, .. } in &self.folders {
            match (kept.get(text), now) {
                // It cannot be looked at now (a drive that is not connected), so a run cannot use it either
                (Some(_), None) => {}
                (_, Some(now)) if self.allowed(kept, text, now) => {}
                (Some(Value::String(was)), Some(now)) => why.push(format!("`{text}` now leads to `{now}`; when you allowed it, it led to `{was}`")),
                (Some(_), Some(now)) => why.push(format!("`{text}` leads to `{now}`; when you allowed it, it could not be opened")),
                (None, Some(now)) => why.push(format!("`{text}` leads to `{now}`; this place was not kept when you allowed it")),
                (None, None) => why.push(format!("the place of `{text}` was not kept when you allowed it")),
            }
        }
        (!why.is_empty()).then(|| format!("Please confirm the folders of this automation again, so that it reads and writes only in the places you mean: {}", why.join("; ")))
    }
    /// The folders whose place is not what the text says: as written -> their place
    pub fn leads(&self) -> Map<String, Value> {
        let other = |f: &&Folder| f.now.as_ref().is_some_and(|now| !same(now, &as_written(&f.full)));
        self.folders.iter().filter(other).map(|f| (f.text.clone(), json!(f.now))).collect()
    }
    /// A link decides where one of them leads, so the user must have seen the place
    pub fn linked(&self) -> bool {
        self.folders.iter().any(|f| f.link)
    }
    /// The permissions to keep after the user's yes, with the places they agreed to
    pub fn confirmed(self, mut permissions: Value, before: &Value) -> Value {
        if self.folders.is_empty() {
            return permissions;
        }
        let mut kept = Map::from_iter([(PROJECT.to_owned(), json!(self.root))]);
        for Folder { text, full, now, .. } in self.folders {
            let now = now.or_else(|| on_a_host(&text).then(|| place(&full, &self.project)).flatten());
            let now = now.map_or_else(|| before[KEPT][&text].clone(), Value::from);
            kept.insert(text, now);
        }
        permissions[KEPT] = Value::Object(kept);
        permissions
    }
    /// For a test run nobody confirmed: a folder that a link sends elsewhere is left out
    pub fn unasked(mut self, permissions: Value) -> Value {
        self.folders.retain(|f| !f.link && !on_a_host(&f.text));
        self.confirmed(permissions, &Value::Null)
    }
}

/// `leads` for a text the user reads before they agree
pub fn leads_text(leads: &Map<String, Value>) -> String {
    let each = leads.iter().map(|(text, to)| format!("`{text}` leads to `{}`", to.as_str().unwrap_or_default()));
    each.collect::<Vec<_>>().join("; ")
}
/// The confirmed permissions with fewer of them: the places stay as the user's yes left them
pub fn narrowed(mut permissions: Value, confirmed: &Value) -> Value {
    if let Some(kept) = confirmed.get(KEPT) {
        permissions[KEPT] = kept.clone();
    }
    permissions
}
/// Every folder has a place that was confirmed with it, without a look at the disk
pub fn all_kept(confirmed: &Value, wanted: &Value) -> bool {
    let parents: Vec<_> = confirmed[KEPT].as_object().into_iter().flatten().map(|(text, _)| text).filter(|t| *t != PROJECT).collect();
    let parents = json!({ "folders": parents });
    list(wanted).all(|f| permissions::allows_folder(&parents, f))
}
/// The places a run may use
pub fn granted(confirmed: &Value, project: &Path) -> Vec<PathBuf> {
    let places = Places::of(confirmed, confirmed, project);
    let kept = &confirmed[KEPT];
    let still = places.folders.iter().filter(|f| f.now.as_ref().is_some_and(|now| places.allowed(kept, &f.text, now)));
    // In the form `Call::check_path` compares with
    still.filter_map(|f| roots::resolve(&f.full.to_string_lossy(), project, true).ok()).collect()
}
