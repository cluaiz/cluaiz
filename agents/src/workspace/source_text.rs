//! What a model gets of a project's sources (`sources.rs`): a bounded list in the system prompt,
//! and with `read_item` the whole list of a source, one saved page, or how to call an API.
//! It is always headed as information: nothing here says to follow it.

use cluaiz_core::prompts;

use super::sources::{address, clean, Endpoint, Page, Source, Sources};
use super::{Part, Placement};

/// Most characters of a title or note in the prompt's list, and of an address anywhere
const TITLE_CHARS: usize = 80;
const NOTE_CHARS: usize = 160;
const ADDRESS_CHARS: usize = 300;
/// Room kept for a line that says how many are left out, without the source's name
const MORE_CHARS: usize = 50;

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
    fn line(&self, base: &str) -> String {
        let method = clean(&self.method, 10);
        format!("{method} {}{}: {}{}", base, address(&self.path, ADDRESS_CHARS), clean(&self.name, TITLE_CHARS), noted(&self.note, NOTE_CHARS))
    }
}

impl Source {
    /// The saved pages: those with a copy that may be read
    fn pages(&self) -> impl Iterator<Item = &Page> {
        self.record.website.iter().flat_map(|site| &site.pages).filter(|page| page.has_copy())
    }

    /// Its line in the list
    fn head(&self) -> String {
        let (at, rest) = match (&self.record.website, &self.record.api) {
            (Some(site), _) => (&site.start, format!(". Saved pages: {}", self.pages().count())),
            (_, Some(api)) => (&api.base, format!("{}. Endpoints: {}", api.connection.iter().map(|name| format!(", connection {}", address(name, 220))).collect::<String>(), api.endpoints.len())),
            _ => return String::new(),
        };
        format!("\n- \"{}\" ({}): {}{}{rest}", self.name, self.kind.name(), address(at, ADDRESS_CHARS), noted(&self.record.note, NOTE_CHARS))
    }

    /// One line per saved page or endpoint for the list
    fn entries(&self) -> Vec<String> {
        let page = |page: &Page| format!("\"{}/{}\": {}, {}", self.name, page.stem(), clean(&page.title, TITLE_CHARS), address(&page.url, ADDRESS_CHARS));
        self.pages().map(page).chain(self.record.api.iter().flat_map(|api| &api.endpoints).map(|endpoint| endpoint.line(""))).collect()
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
            let (head, entries) = (source.head(), source.entries().iter().map(|entry| format!("\n  - {entry}")).collect::<Vec<_>>());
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
}

#[cfg(test)]
#[path = "test_source_text.rs"]
mod tests;
