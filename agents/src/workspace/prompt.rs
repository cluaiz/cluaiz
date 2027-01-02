//! A workspace in the system prompt, within a budget that follows the model's context.
//!
//! Four parts, each led by a managed prompt (`cluaiz_core::prompts`):
//!
//! 1. **Instructions** (`workspace.instructions`): the AGENTS.md files, farthest first. A share
//!    of the room is kept for the global file (`global.room_pct`); then the nearest files come first. A file that does not fit whole is cut, and says how to read the
//!    rest.
//! 2. **Rules** (`workspace.rules`): every `always_on` rule, whole. A rule is never cut: one that
//!    does not fit goes to the index instead.
//! 3. **Index** (`workspace.index`): one line per `model_decision` and `glob` rule,
//!    skill and live memory fact (and per always-on rule that did not fit): its name and
//!    description (a fact's description is the fact). The model reads
//!    one with `read_item`. `manual` rules and skills are left out (the user names them).
//!
//! 4. **Sources** (`workspace.sources`): the project's saved websites and APIs, within their own
//!    share (`sources.room_pct`), as information (`source_text.rs`).
//!
//! The index is placed first in the budget, because without it the model cannot find anything.

use cluaiz_core::prompts;

use super::{Kind, Trigger, Workspace};

/// The name of the meta-tool that reads an item
pub const READ_ITEM: &str = "read_item";
/// The share of the context the workspace may use, as characters per context token: at about 4
/// characters a token this is a quarter of the context
const CHARS_PER_CONTEXT_TOKEN: usize = 1;
/// Most characters for the workspace in any context
const MAX_CHARS: usize = 48_000;
/// Most characters of one index line's description
const INDEX_DESCRIPTION_CHARS: usize = 160;

/// The characters the workspace may use for a context of `n_ctx` tokens
pub fn budget_for(n_ctx: usize) -> usize {
    (n_ctx * CHARS_PER_CONTEXT_TOKEN).min(MAX_CHARS)
}

/// How one file ended up in the prompt
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// Its whole text is in the prompt
    Whole,
    /// Part of its text is in the prompt
    Cut,
    /// Its name and description are in the index
    Index,
    /// Not in the prompt (no room, or a manual rule)
    Left,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Part {
    /// "instructions", or the kind of an item or source ("rule", "skill", "memory", "website", "api")
    pub kind: String,
    pub name: String,
    pub placement: Placement,
    /// Characters it takes in the prompt
    pub chars: usize,
    /// Characters of its file
    pub total: usize,
}

/// The workspace's part of the system prompt and what went where
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct WorkspacePrompt {
    pub text: String,
    pub budget: usize,
    pub parts: Vec<Part>,
}

fn kind_name(kind: Kind) -> &'static str {
    kind.name()
}

impl Workspace {
    /// The workspace's part of the system prompt within `budget` characters
    pub fn prompt(&self, budget: usize) -> WorkspacePrompt {
        self.prompt_for(budget, true)
    }

    /// [`Self::prompt`]; `can_read`: the model may call `read_item`. Without it, what only that
    /// function opens (rules and skills of the index, sources) is not named: told to call a
    /// function it does not have, a small model writes the call into its answer.
    pub fn prompt_for(&self, budget: usize, can_read: bool) -> WorkspacePrompt {
        let (sources_text, mut parts) = if can_read { self.sources.index(budget * usize::from(self.sources.room_pct) / 100) } else { Default::default() };
        // The blank lines between the sections
        let sources_room = if sources_text.is_empty() { 0 } else { sources_text.len() + 2 };
        let budget_left = budget.saturating_sub(4 + sources_room);

        // Always-on rules with their text; the ones that do not fit whole join the index
        let always: Vec<(&super::Item, String)> = self
            .rules
            .iter()
            .filter(|rule| rule.trigger == Some(Trigger::AlwaysOn))
            .map(|rule| (rule, rule.body().unwrap_or_default()))
            .collect();

        // 1. The index of everything read on demand: placed first. Room is also kept for the
        //    index line of every always-on rule, in case it does not fit whole.
        let index_line = |item: &super::Item, note: &str| {
            let description: String = item.description.chars().take(INDEX_DESCRIPTION_CHARS).collect();
            let globs = if item.trigger == Some(Trigger::Glob) { format!(" (for files {})", item.globs.join(", ")) } else { String::new() };
            format!("\n- {} ({}{note}){globs}: {}", item.name, kind_name(item.kind), if description.is_empty() { "-" } else { &description })
        };
        let always_lines: Vec<String> = always.iter().map(|(rule, _)| index_line(rule, ", always on")).collect();
        let on_demand: Vec<&super::Item> = self
            .index()
            .filter(|item| !matches!(item.trigger, Some(Trigger::AlwaysOn) | Some(Trigger::Manual)))
            .filter(|item| can_read || item.kind == Kind::Memory)
            .collect();
        let index_heading = prompts::text(if can_read { "workspace.index" } else { "workspace.facts" });
        let mut reserve: usize = always_lines.iter().map(String::len).sum();
        let mut used = index_heading.len();
        let mut index_lines: Vec<String> = Vec::new();
        for item in &on_demand {
            let line = index_line(item, "");
            if used + reserve + line.len() > budget_left {
                parts.push(Part { kind: kind_name(item.kind).into(), name: item.name.clone(), placement: Placement::Left, chars: 0, total: item.description.len() });
                continue;
            }
            used += line.len();
            parts.push(Part { kind: kind_name(item.kind).into(), name: item.name.clone(), placement: Placement::Index, chars: line.len(), total: item.description.len() });
            index_lines.push(line);
        }
        if index_lines.is_empty() && always.is_empty() {
            used = 0;
        }

        // 2. Instructions: the nearest files take what is left first
        let heading = prompts::text("workspace.instructions");
        let available = budget_left.saturating_sub(used + reserve);
        let mut left = available.saturating_sub(heading.len());
        let mut kept: Vec<(usize, String)> = Vec::new();
        // The global file comes first, in its share and in what the others leave free
        let is_global = |file: &super::Instruction| file.label == super::instructions::GLOBAL || file.label == super::instructions::ORGANISATION;
        let others: usize = self.instructions.iter().filter(|file| !is_global(file)).map(|file| file.text.len() + file.label.len() + 5).sum();
        let mut order: Vec<(usize, &super::Instruction)> = self.instructions.iter().enumerate().rev().collect();
        order.sort_by_key(|(_, file)| !is_global(file));
        for (i, file) in order {
            let total = file.text.chars().count();
            let header = format!("\n\n## {}\n", file.label);
            let share = if is_global(file) { left.saturating_sub(others).max(left * usize::from(self.global_room_pct) / 100) } else { left };
            if share <= header.len() + 200 {
                parts.push(Part { kind: "instructions".into(), name: file.label.clone(), placement: Placement::Left, chars: 0, total });
                continue;
            }
            let room = share - header.len();
            let (text, placement) = if file.text.len() <= room {
                (file.text.clone(), Placement::Whole)
            } else {
                let note = if can_read { prompts::render("workspace.cut", &[("name", &file.label)]) } else { prompts::text("workspace.cut_only") };
                let note = format!("\n{note}");
                (format!("{}{note}", prefix(&file.text, room.saturating_sub(note.len()))), Placement::Cut)
            };
            let block = format!("{header}{text}");
            left = left.saturating_sub(block.len());
            parts.push(Part { kind: "instructions".into(), name: file.label.clone(), placement, chars: block.chars().count(), total });
            kept.push((i, block));
        }
        kept.sort_by_key(|(i, _)| *i);
        let mut instructions_text = String::new();
        if !kept.is_empty() {
            instructions_text.push_str(&heading);
            for (_, block) in &kept {
                instructions_text.push_str(block);
            }
        } else {
            left = available;
        }

        // 3. Always-on rules, whole when they fit (in what is left and in their own index line),
        //    else in the index; never cut
        let rules_heading = prompts::text("workspace.rules");
        let mut rules_text = String::new();
        let mut room = (left + reserve).saturating_sub(rules_heading.len());
        for ((rule, body), line) in always.iter().zip(&always_lines) {
            reserve -= line.len();
            let block = format!("\n\n## {}\n{}", rule.name, body);
            if !body.is_empty() && block.len() + reserve <= room {
                room -= block.len();
                rules_text.push_str(&block);
                parts.push(Part { kind: "rule".into(), name: rule.name.clone(), placement: Placement::Whole, chars: block.chars().count(), total: body.chars().count() });
            } else if !can_read {
                parts.push(Part { kind: "rule".into(), name: rule.name.clone(), placement: Placement::Left, chars: 0, total: body.chars().count() });
            } else {
                // No room for the whole rule: the model finds it in the index and reads it
                room = room.saturating_sub(line.len());
                index_lines.push(line.clone());
                parts.push(Part { kind: "rule".into(), name: rule.name.clone(), placement: Placement::Index, chars: line.len(), total: body.chars().count() });
            }
        }
        // A context too small even for the index: the last index lines are left out
        let fixed = [&instructions_text, &rules_text].iter().map(|text| text.len()).sum::<usize>()
            + if rules_text.is_empty() { 0 } else { rules_heading.len() };
        while !index_lines.is_empty() && fixed + index_heading.len() + index_lines.iter().map(String::len).sum::<usize>() > budget_left {
            let line = index_lines.pop().unwrap_or_default();
            if let Some(part) = parts.iter_mut().rev().find(|part| part.placement == Placement::Index && part.chars == line.len()) {
                part.placement = Placement::Left;
                part.chars = 0;
            }
        }
        for item in self.rules.iter().chain(&self.skills).filter(|item| item.trigger == Some(Trigger::Manual)) {
            parts.push(Part { kind: kind_name(item.kind).into(), name: item.name.clone(), placement: Placement::Left, chars: 0, total: 0 });
        }

        let mut sections = Vec::new();
        if !instructions_text.is_empty() {
            sections.push(instructions_text);
        }
        if !rules_text.is_empty() {
            sections.push(format!("{rules_heading}{rules_text}"));
        }
        if !index_lines.is_empty() {
            sections.push(format!("{index_heading}{}", index_lines.concat()));
        }
        if !sources_text.is_empty() {
            sections.push(sources_text);
        }
        WorkspacePrompt { text: sections.join("\n\n"), budget, parts }
    }

    /// What `read_item` returns for a name: an item of the index, a source or one of its pages
    /// (`source_text.rs`), or an instruction file by its label (`.agents/AGENTS.md`). Err lists the names it knows.
    pub fn read_item(&self, name: &str, kind: Option<&str>) -> Result<(String, String), String> {
        let wanted = name.trim().trim_matches('"').trim_start_matches('/');
        let kind = kind.and_then(Kind::parse);
        if self.find(wanted, kind).is_none() && matches!(kind, None | Some(Kind::Website | Kind::Api)) {
            if let Some(source) = self.sources.read(wanted, kind) {
                return source;
            }
        }
        if (kind == Some(Kind::Memory) || kind.is_none() && self.find(wanted, kind).is_none()) && self.memory_error.is_some() {
            return Err(self.memory_error.clone().unwrap_or_default());
        }
        if let Some(item) = self.find(wanted, kind) {
            let body = item.body()?;
            let heading = match item.kind {
                Kind::Skill => format!("Skill {} (its files are in {})", item.name, item.folder().display()),
                Kind::Memory => format!("Memory {} ({})", item.name, item.path.display()),
                _ => format!("Rule {}", item.name),
            };
            return Ok((format!("{} · {} lines", item.name, body.lines().count()), format!("{heading}:\n\n{body}")));
        }
        if let Some(file) = self.instructions.iter().find(|file| file.label.eq_ignore_ascii_case(wanted)) {
            let text = std::fs::read_to_string(&file.path).map_err(|error| format!("{}: {error}", file.path.display()))?;
            let body = super::split_front_matter(&text).1;
            return Ok((format!("{} · {} lines", file.label, body.lines().count()), format!("{}:\n\n{body}", file.label)));
        }
        let items = self.index().filter(|item| item.trigger != Some(Trigger::Manual)).map(|item| item.name.as_str());
        let names: Vec<&str> = items.chain(self.sources.items.iter().take(self.sources.listed).map(|source| source.name.as_str())).collect();
        Err(format!("there is nothing named '{wanted}'. Names: {}", names.join(", ")))
    }

    /// The `read_item` schema, when there is anything to read
    pub fn read_item_schema(&self) -> Option<serde_json::Value> {
        let sources = !self.sources.items.is_empty();
        if self.index().next().is_none() && self.instructions.is_empty() && !sources {
            return None;
        }
        let mut description = prompts::text("workspace.read_item");
        let mut kinds = vec!["rule", "skill", "memory"];
        if sources {
            description = format!("{description} {}", prompts::text("workspace.read_source"));
            kinds.extend(["website", "api"]);
        }
        Some(serde_json::json!({
            "type": "function",
            "function": {
                "name": READ_ITEM,
                "description": description,
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "The name as listed" },
                        "kind": { "type": "string", "enum": kinds, "description": "When two items have the same name: the kind in brackets after it" }
                    },
                    "required": ["name"]
                }
            }
        }))
    }
}

/// The longest start of `text` within `bytes`, ending on a character boundary
fn prefix(text: &str, bytes: usize) -> &str {
    if text.len() <= bytes {
        return text;
    }
    let mut end = bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
