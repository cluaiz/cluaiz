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

use super::Kind;

/// The folder of the sources in a project's folder and in the Personal folder
pub const FOLDER: &str = "sources";
const FORMAT: &str = "cluaiz.source/1";
/// Largest `source.json` read; one of 1,000 pages is about 300 KB
const MAX_RECORD_BYTES: u64 = 1024 * 1024;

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
