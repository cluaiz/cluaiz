//! What a model gets of a project's sources (`sources.rs`): a bounded list in the system prompt,
//! and with `read_item` the whole list of a source, one saved page, or how to call an API.
//! It is always headed as information: nothing here says to follow it.

use cluaiz_core::prompts;

use super::sources::{address, clean, read_inside, Api, Endpoint, Page, Source, Sources};
use super::{split_front_matter, Kind, Part, Placement};

/// Most characters of a title or note in the prompt's list, and of an address anywhere
const TITLE_CHARS: usize = 80;
const NOTE_CHARS: usize = 160;
const ADDRESS_CHARS: usize = 300;
/// Room kept for a line that says how many are left out, without the source's name
const MORE_CHARS: usize = 50;
/// Lines of a list one `read_item` returns; `<name>/from <n>` reads on
const READ_LINES: usize = 100;
/// Largest copy of a page `read_item` returns; a cut page would look whole to the model
const MAX_PAGE_BYTES: u64 = 256 * 1024;

/// `. Note: text`, or nothing when there is none
fn noted(note: &Option<String>, max: usize) -> String {
    let note = clean(note.as_deref().unwrap_or_default(), max);
    if note.is_empty() { note } else { format!(". Note: {note}") }
}

impl Page {
    /// The name `read_item` takes after its website's: the copy's file name without `.md`
    fn stem(&self) -> &str {
        self.file.strip_suffix(".md").unwrap_or(&self.file)
    }

    /// Its copy is named by a plain `.md` file name: no folder, drive, stream or `..`
    fn has_copy(&self) -> bool {
        self.stem() != self.file && !self.stem().is_empty() && clean(&self.file, usize::MAX) == self.file && !self.file.contains(['/', '\\', ':'])
    }
}

impl Endpoint {
    /// Its whole address after `base`; the path alone when there is none
    fn address(&self, base: &str) -> String {
        let path = address(&self.path, ADDRESS_CHARS);
        let joint = if path.is_empty() || path.starts_with(['/', '?']) { "" } else { "/" };
        format!("{}{joint}{path}", base.trim_end_matches('/'))
    }

    fn line(&self, base: &str) -> String {
        let method = clean(&self.method, 10);
        format!("{method} {}: {}{}", self.address(base), clean(&self.name, TITLE_CHARS), noted(&self.note, NOTE_CHARS))
    }
}

impl Api {
    /// The saved connection; a text that is no reference (a key by mistake) is never shown
    pub(super) fn connection(&self) -> Option<&str> {
        self.connection.as_deref().filter(|name| crate::plugins::http::connection::valid_reference(name))
    }

    fn sign_in(&self) -> String {
        match self.connection() {
            Some(name) => format!("send \"connection\": \"{name}\" in every call. The Engine adds the key: never ask for it and never write one"),
            None if self.sign_in == "none" => "no sign-in".into(),
            None => "needed, but no connection is saved. Do not call it; tell the user to add the key to this API in the project".into(),
        }
    }
}

/// The lines from `from` (counted from 1), and how to read on
fn part(heading: String, lines: &[String], from: usize, name: &str) -> Result<(String, String), String> {
    if from == 0 || from > lines.len().max(1) {
        return Err(format!("\"{name}\" has {} lines", lines.len()));
    }
    let end = lines.len().min(from - 1 + READ_LINES);
    let mut text = lines[from - 1..end].iter().fold(format!("{heading}\n"), |text, line| format!("{text}\n- {line}"));
    if end < lines.len() {
        text.push_str(&format!("\n- {} more: read_item \"{name}/from {}\"", lines.len() - end, end + 1));
    }
    Ok((format!("{name} · {} of {}", end + 1 - from, lines.len()), text))
}

impl Source {
    /// The saved pages: those with a copy that may be read
    fn pages(&self) -> impl Iterator<Item = &Page> {
        self.record.website.iter().flat_map(|site| &site.pages).filter(|page| page.has_copy())
    }

    /// Where it is: a website's first address, an API's base address
    pub fn url(&self) -> String {
        let at = self.record.website.as_ref().map(|site| &site.start).or(self.record.api.as_ref().map(|api| &api.base));
        address(at.map_or("", String::as_str), ADDRESS_CHARS)
    }

    /// The user's note, on one line
    pub fn note(&self) -> String {
        clean(self.record.note.as_deref().unwrap_or_default(), NOTE_CHARS)
    }

    /// How many saved pages or endpoints it has
    pub fn count(&self) -> usize {
        self.pages().count() + self.record.api.as_ref().map_or(0, |api| api.endpoints.len())
    }

    /// Its line in the list
    fn head(&self) -> String {
        let connection = self.record.api.as_ref().and_then(Api::connection).map(|name| format!(", connection {name}")).unwrap_or_default();
        let what = if self.kind == Kind::Website { "Saved pages" } else { "Endpoints" };
        format!("\"{}\" ({}): {}{}{connection}. {what}: {}", self.name, self.kind.name(), self.url(), noted(&self.record.note, NOTE_CHARS), self.count())
    }

    /// One line per saved page or endpoint for the list
    fn entries(&self) -> Vec<String> {
        let page = |page: &Page| format!("\"{}/{}\": {}, {}{}", self.name, page.stem(), clean(&page.title, TITLE_CHARS), address(&page.url, ADDRESS_CHARS), noted(&page.note, NOTE_CHARS));
        self.pages().map(page).chain(self.record.api.iter().flat_map(|api| &api.endpoints).map(|endpoint| endpoint.line(""))).collect()
    }

    /// The whole description: its pages or endpoints from line `from` on
    fn describe(&self, from: usize) -> Result<(String, String), String> {
        let note = noted(&self.record.note, 600);
        let (heading, lines) = match (&self.record.website, &self.record.api) {
            (Some(site), _) => {
                let missing = site.pages.iter().filter(|page| !page.has_copy());
                let missing = missing.map(|page| format!("No copy: {}, {}", clean(&page.title, TITLE_CHARS), address(&page.url, ADDRESS_CHARS)));
                let values = [("name", self.name.as_str()), ("url", &address(&site.start, ADDRESS_CHARS)), ("note", &note)];
                (prompts::render("workspace.source_website", &values), self.entries().into_iter().chain(missing).collect())
            }
            (_, Some(api)) => {
                let base = address(&api.base, ADDRESS_CHARS);
                let methods = clean(&api.methods.join(", "), NOTE_CHARS);
                let values = [("name", self.name.as_str()), ("url", &base), ("note", &note), ("methods", &methods), ("sign_in", &api.sign_in())];
                (prompts::render("workspace.source_api", &values), api.endpoints.iter().map(|endpoint| endpoint.line(&base)).collect::<Vec<_>>())
            }
            _ => return Err(format!("\"{}\" has no description", self.name)),
        };
        part(heading, &lines, from, &self.name)
    }

    /// The copy of one page, headed as text of a website
    fn page(&self, name: &str) -> Result<(String, String), String> {
        let stem = name.strip_prefix("pages/").unwrap_or(name);
        let stem = stem.strip_suffix(".md").unwrap_or(stem);
        let page = self.pages().find(|page| page.stem().eq_ignore_ascii_case(stem));
        let page = page.ok_or_else(|| format!("\"{}\" has no saved page \"{stem}\". read_item \"{}\" lists what it has", self.name, self.name))?;
        let label = format!("{}/{}", self.name, page.stem());
        let text = read_inside(&self.folder, &self.folder.join("pages").join(&page.file), MAX_PAGE_BYTES).map_err(|error| format!("{label}: {error}"))?;
        let (front, body) = split_front_matter(&text);
        let field = |key: &str| front.get(key).and_then(|value| value.as_str());
        let url = address(field("url").unwrap_or(&page.url), ADDRESS_CHARS);
        let copied = clean(field("copied").or(page.checked.as_deref()).unwrap_or("on an unknown date"), 40);
        let heading = prompts::render("workspace.source_page", &[("title", &clean(&page.title, TITLE_CHARS)), ("url", &url), ("copied", &copied)]);
        Ok((format!("{label} · {} lines", body.lines().count()), format!("{heading}\n\n{body}")))
    }
}

impl Sources {
    /// The list for the system prompt within `room` bytes. Every source's own line comes before any
    /// page or endpoint, and those share what is left evenly, so one big website never hides another
    /// source. What is left out is counted, with the name that reads it.
    pub(super) fn index(&self, room: usize) -> (String, Vec<Part>) {
        let heading = prompts::text("workspace.sources");
        let mut left = room.saturating_sub(heading.len() + MORE_CHARS);
        let mut shown = Vec::new();
        for source in &self.items {
            let (head, entries) = (format!("\n- {}", source.head()), source.entries().iter().map(|entry| format!("\n  - {entry}")).collect::<Vec<_>>());
            let cost = head.len() + if entries.is_empty() { 0 } else { MORE_CHARS + source.name.len() };
            if cost > left {
                break;
            }
            left -= cost;
            shown.push((head, entries));
        }
        let mut text = String::new();
        let mut parts = Vec::new();
        for (at, source) in self.items.iter().enumerate() {
            let Some((head, entries)) = shown.get(at) else {
                parts.push(Part { kind: source.kind.name().into(), name: source.name.clone(), placement: Placement::Left, chars: 0, total: 0 });
                continue;
            };
            let share = left / (shown.len() - at);
            let mut used = 0;
            let fit = entries.iter().take(self.listed).take_while(|line| { used += line.len(); used <= share }).count();
            let lines = entries[..fit].concat();
            left -= lines.len();
            let mut block = format!("{head}{lines}");
            if fit < entries.len() {
                block.push_str(&format!("\n  - {} more: read_item \"{}\" lists them", entries.len() - fit, source.name));
            }
            parts.push(Part { kind: source.kind.name().into(), name: source.name.clone(), placement: Placement::Index, chars: block.chars().count(), total: head.chars().count() + entries.concat().chars().count() });
            text.push_str(&block);
        }
        if shown.is_empty() {
            return (String::new(), parts);
        }
        if shown.len() < self.items.len() {
            text.push_str(&format!("\n- {} more: read_item \"sources\" lists them", self.items.len() - shown.len()));
        }
        (format!("{heading}{text}"), parts)
    }

    /// What `read_item` returns for `<source>`, `<website>/<page>`, `sources`, and `<name>/from <n>`
    /// for the rest of a long list. None when no source is meant.
    pub fn read(&self, wanted: &str, kind: Option<Kind>) -> Option<Result<(String, String), String>> {
        let (name, rest) = wanted.split_once('/').unwrap_or((wanted, ""));
        let from = if rest.is_empty() { Some(1) } else { rest.strip_prefix("from ").and_then(|line| line.trim().parse().ok()) };
        let source = self.items.iter().find(|source| kind.is_none_or(|kind| source.kind == kind) && source.name.to_lowercase() == name.to_lowercase());
        match (source, from) {
            (Some(source), Some(from)) => Some(source.describe(from)),
            (Some(source), None) => Some(source.page(rest)),
            (None, Some(from)) if name.eq_ignore_ascii_case(super::sources::FOLDER) && !self.items.is_empty() => {
                Some(part(prompts::text("workspace.sources"), &self.items.iter().map(Source::head).collect::<Vec<_>>(), from, super::sources::FOLDER))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "test_source_text.rs"]
mod tests;

#[cfg(test)]
#[path = "test_source_read.rs"]
mod read_tests;
