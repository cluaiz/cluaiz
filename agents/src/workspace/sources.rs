//! A project's sources: websites and external APIs the user saved as knowledge.
//!
//! ```text
//! <project folder in the workspace>/sources/websites/<folder>/source.json, pages/<page>.md
//! <project folder in the workspace>/sources/apis/<folder>/source.json
//! ```
//!
//! They sit beside `.agents/`, which holds what tells an agent how to work; a source only informs.
//! The Personal ones are in `<CLUAIZ_HOME>/workspace/sources/`. The App writes the files; this module
//! only reads them. Titles, names and paths in a record can come from a website, so nothing of a
//! record is trusted: texts are cut to one clean line and a file is opened only inside its source's
//! own folder. A record never holds a key, only the name of a saved connection.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::{projects, same_file, Kind};
use crate::memory::{backends::records, directory};

/// The folder of the sources in a project's folder and in the Personal folder
pub const FOLDER: &str = "sources";
const FORMAT: &str = "cluaiz.source/1";
/// Largest `source.json` read; one of 1,000 pages is about 300 KB
const MAX_RECORD_BYTES: u64 = 1024 * 1024;
/// Most characters of a source's name
const NAME_CHARS: usize = 60;

/// The sources a chat gets, and how much of them its prompt lists
#[derive(Default)]
pub struct Sources {
    pub items: Vec<Source>,
    /// Share of the workspace's room in the prompt, 0 to 100
    pub room_pct: u8,
    /// Most pages or endpoints of one source in the prompt
    pub listed: usize,
}

pub struct Source {
    /// `Kind::Website` or `Kind::Api`
    pub kind: Kind,
    /// The name it is read by: one clean line without `/`
    pub name: String,
    /// Its folder, with `source.json`
    pub folder: PathBuf,
    /// Where it was found, as shown to the user: `sources/websites`
    pub found_in: String,
    pub(super) record: Record,
}

#[derive(Deserialize)]
pub(super) struct Record {
    format: String,
    kind: String,
    name: String,
    pub note: Option<String>,
    pub website: Option<Website>,
    pub api: Option<Api>,
}

#[derive(Deserialize)]
pub(super) struct Website {
    pub start: String,
    pub pages: Vec<Page>,
}

#[derive(Deserialize)]
pub(super) struct Page {
    pub url: String,
    pub title: String,
    /// Its copy in `pages/`; empty until it was copied
    pub file: String,
    pub note: Option<String>,
    pub checked: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Api {
    pub base: String,
    pub sign_in: String,
    pub methods: Vec<String>,
    pub endpoints: Vec<Endpoint>,
    pub connection: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Endpoint {
    pub name: String,
    pub method: String,
    pub path: String,
    pub note: Option<String>,
}

/// Characters nobody sees: zero-width, text direction and tag characters
pub(super) fn hidden(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

fn cut(text: String, max: usize) -> String {
    if text.chars().count() <= max { text } else { text.chars().take(max.saturating_sub(1)).chain(['…']).collect() }
}

/// A text of a record as one line of at most `max` characters, without the marks a prompt is built with
pub(super) fn clean(text: &str, max: usize) -> String {
    let plain: String = text
        .chars()
        .map(|c| match c {
            c if c.is_control() || hidden(c) => ' ',
            '"' | '`' | '<' | '>' | '[' | ']' | '{' | '}' | '|' => '\'',
            c => c,
        })
        .collect();
    cut(plain.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// An address or path of a record: [`clean`], but `{id}` and `filter[x]` stay as an API writes them
pub(super) fn address(text: &str, max: usize) -> String {
    let marks = |c: char| c.is_whitespace() || c.is_control() || hidden(c) || matches!(c, '"' | '`' | '<' | '>' | '|');
    cut(text.chars().filter(|c| !marks(*c)).collect(), max)
}

/// The text of a file inside `folder` (canonical), of at most `max` bytes. A link out of it is refused
pub(super) fn read_inside(folder: &Path, file: &Path, max: u64) -> Result<String, String> {
    let real = file.canonicalize().map_err(|_| "the file is missing".to_string())?;
    if !real.starts_with(folder) {
        return Err("it leads out of its folder".into());
    }
    let data = std::fs::metadata(&real).map_err(|error| error.to_string())?;
    if !data.is_file() {
        return Err("it is not a file".into());
    }
    if data.len() > max {
        return Err(format!("it is larger than {} KB", max / 1024));
    }
    std::fs::read_to_string(&real).map_err(|error| error.to_string())
}

fn read_record(kind: Kind, folder: &Path) -> Result<Record, String> {
    let text = read_inside(folder, &folder.join("source.json"), MAX_RECORD_BYTES)?;
    // Only the line: the text of a JSON error repeats a value of the file
    let record: Record = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| format!("not a valid record (line {})", error.line()))?;
    let complete = if kind == Kind::Website { record.website.is_some() } else { record.api.is_some() };
    if record.format != FORMAT || record.kind != kind.name() || !complete {
        return Err(format!("not a {FORMAT} record of kind {}", kind.name()));
    }
    Ok(record)
}

/// The role `user` has in a project, or with None in Personal: `owner` for the local owner, else the
/// role in an organisation the project belongs to (the owner's personal organisation, which also has
/// Personal). An API key and a signed-in user are their own users. None: it may not know of it.
pub fn role(user: &str, project: Option<&str>) -> anyhow::Result<Option<String>> {
    if user == directory::LOCAL_USER {
        return Ok(Some("owner".into()));
    }
    let owners = directory::personal_org(directory::LOCAL_USER);
    let mut found: Option<String> = None;
    for org in directory::orgs_of(user)? {
        let has = match project {
            Some(id) if !records::files_primary("project", id)? => records::get_for_org("project", id, &org.id)?.is_some(),
            _ => org.id == owners,
        };
        // Of two organisations the one that lets the user do more counts
        if has && found.as_deref().is_none_or(|role| role == "viewer") {
            found = org.role_of(user).map(str::to_string);
        }
    }
    Ok(found)
}

/// Whether `user` may read the sources of a project, or with None the Personal ones
pub fn may_read(user: &str, project: Option<&str>) -> bool {
    role(user, project).map(|role| role.is_some()).unwrap_or_else(|error| {
        tracing::warn!("Sources are left out, the access check failed: {error:#}");
        false
    })
}

/// Whether `user` may work on the sources of the project that has `dir`, or of Personal when none has
pub fn may_add(user: &str, dir: &Path) -> bool {
    let _guard = projects::lock();
    let known = projects::Projects::shared().local();
    let project = dir.ancestors().find_map(|place| known.iter().find(|found| same_file(&found.work_dir, place)));
    may_read(user, project.map(|found| found.project.id.as_str()))
}

impl Sources {
    /// The sources of a chat in `dir` (`root` is its repository root): those of the registered
    /// project whose files are there, from the project's own folder in the workspace, then the
    /// Personal ones, as the settings say. A `sources` folder anywhere else is the user's own.
    pub(super) fn of(root: &Path, dir: &Path, personal: &Path, loads: &cluaiz_core::SourceLoads, user: &str, problems: &mut Vec<String>) -> Self {
        let _guard = projects::lock();
        let mut sources = Self { items: Vec::new(), room_pct: loads.room_pct, listed: loads.listed };
        if loads.project {
            let known = projects::Projects::shared().local();
            let project = [dir, root].into_iter().find_map(|place| known.iter().find(|found| same_file(&found.work_dir, place)));
            if let Some(found) = project.filter(|found| may_read(user, Some(&found.project.id))) {
                sources.add(&found.folder, FOLDER, problems);
            }
        }
        if loads.personal && may_read(user, None) {
            sources.add(personal, "~/.cluaiz/workspace/sources", problems);
        }
        sources
    }

    /// Adds the sources of `home` (a project's folder, or the Personal one). A source it has already,
    /// from a nearer home, hides one of the same name and kind.
    pub(super) fn add(&mut self, home: &Path, label: &str, problems: &mut Vec<String>) {
        let place = home.join(FOLDER);
        let Ok(data) = std::fs::symlink_metadata(&place) else { return };
        let root = match place.canonicalize() {
            Ok(root) if data.is_dir() => root,
            _ => return problems.push(format!("{} is not used: it is a link or not a folder", place.display())),
        };
        let mut found: Vec<Source> = Vec::new();
        for kind in [Kind::Website, Kind::Api] {
            let Ok(entries) = std::fs::read_dir(root.join(kind.folder())) else { continue };
            let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
            folders.sort();
            for path in folders {
                let read = path.canonicalize().map_err(|error| error.to_string()).and_then(|real| {
                    if real == path { read_record(kind, &real) } else { Err("it is a link".into()) }
                });
                let record = match read {
                    Ok(record) => record,
                    Err(error) => {
                        problems.push(format!("{} is not used: {error}", path.join("source.json").display()));
                        continue;
                    }
                };
                let id = path.file_name().map(|name| clean(&name.to_string_lossy(), NAME_CHARS)).unwrap_or_default();
                let mut name = clean(&record.name.replace(['/', '\\'], "-"), NAME_CHARS);
                let same = |other: &Source| other.name.to_lowercase() == name.to_lowercase();
                if self.items.iter().any(|other| other.kind == kind && same(other)) {
                    continue;
                }
                if name.is_empty() || found.iter().any(same) {
                    problems.push(format!("{}: its name is empty or used twice; it is listed with its folder's name", path.display()));
                    name = format!("{name} ({id})").trim().to_string();
                }
                found.push(Source { kind, name, folder: path, found_in: format!("{label}/{}", kind.folder()), record });
            }
        }
        self.items.extend(found);
    }
}

#[cfg(test)]
#[path = "test_sources.rs"]
pub(super) mod tests;
