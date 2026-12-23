//! Writes blocks of text one after the other, as Markdown or as plain lines.

/// Elements inside a line; every other one starts a block of its own
fn is_inline(name: &str) -> bool {
    matches!(name, "a" | "abbr" | "b" | "bdi" | "bdo" | "button" | "cite" | "code" | "data" | "del" | "dfn" | "em" | "font" | "i" | "img" | "input" | "ins" | "kbd" | "label" | "mark" | "math" | "meter" | "output" | "picture" | "q" | "rp" | "rt" | "ruby" | "s" | "samp" | "small" | "span" | "strike" | "strong" | "sub" | "sup" | "time" | "tt" | "u" | "var" | "wbr")
}

/// Entries deeper than this are written at its indent, so that a page nested without need does not grow
const MOST_INDENTS: usize = 16;

/// `text` as a block of code that nothing in it can end
pub fn fenced(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}\n{text}\n{fence}")
}

/// Collects a page's text block by block, as Markdown or without marks
#[derive(Default)]
pub struct Writer {
    marks: bool,
    pub out: String,
    pub line: String,
    /// The line being written goes before this mark: `## `, `- `
    mark: String,
    /// One per open list; a number counts the entries of an ordered one
    lists: Vec<Option<usize>>,
    /// Whether what was written last is an entry of a list or table, which the next one follows closely
    tight: bool,
    /// Cells of the row being written, inside a table of plain cells
    pub row: Option<Vec<String>>,
    pub rows: usize,
}

/// `text` of a page so that it stays text in Markdown: a website that shows `[a](b)` or `<b>` does not
/// put a link or HTML into the copy
pub fn escaped(text: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut out = String::with_capacity(text.len());
    let mut before = None;
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        // Inside a word `_` marks nothing, and names like `max_tokens` stay readable
        if matches!(c, '\\' | '`' | '*' | '[' | ']' | '<') || (c == '_' && !(word(before) && word(rest.peek().copied()))) {
            out.push('\\');
        }
        out.push(c);
        before = Some(c);
    }
    // What makes a heading, quote, list, rule or code block at the start of a line
    let first = text.split(' ').next().unwrap_or_default();
    let digits = first.trim_end_matches(['.', ')']);
    let all = |marks: &[char]| !first.is_empty() && first.chars().all(|c| marks.contains(&c));
    if all(&['#']) || all(&['-']) || all(&['+']) || all(&['=']) || text.starts_with('>') || text.starts_with("~~~") {
        out.insert(0, '\\');
    } else if digits.len() + 1 == first.len() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        out.insert(digits.len(), '\\');
    }
    out
}

impl Writer {
    pub fn new(marks: bool) -> Self {
        Self { marks, ..Self::default() }
    }

    fn block(&mut self, text: &str, tight: bool) {
        if !self.out.is_empty() {
            self.out.push_str(if !self.marks || (tight && self.tight) { "\n" } else { "\n\n" });
        }
        self.out.push_str(text);
        self.tight = tight;
    }

    /// Ends the line, except in a table cell, which is one line
    pub fn end(&mut self) {
        if self.row.is_some() {
            return self.line.push(' ');
        }
        let text = self.line.split_whitespace().collect::<Vec<_>>().join(" ");
        self.line.clear();
        if text.is_empty() {
            return;
        }
        let text = if self.marks { escaped(&text) } else { text };
        let entry = !self.lists.is_empty();
        let indent = if self.marks { "  ".repeat(self.lists.len().saturating_sub(1).min(MOST_INDENTS)) } else { String::new() };
        let mark = std::mem::take(&mut self.mark);
        let hang = if entry && mark.is_empty() && self.marks { "  " } else { "" };
        self.block(&format!("{indent}{hang}{mark}{text}"), entry);
    }

    pub fn open(&mut self, name: &str) {
        if name == "br" { return self.line.push(' '); }
        if is_inline(name) { return; }
        self.end();
        if !self.marks || self.row.is_some() { return; }
        match name {
            "ul" | "menu" => self.lists.push(None),
            "ol" => self.lists.push(Some(0)),
            "li" => self.mark = match self.lists.last_mut() {
                Some(Some(count)) => { *count += 1; format!("{count}. ") }
                _ => "- ".into(),
            },
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.mark.push_str(&format!("{} ", "#".repeat(usize::from(name.as_bytes()[1] - b'0')))),
            _ => {}
        }
    }

    pub fn close(&mut self, name: &str) {
        if is_inline(name) { return; }
        self.end();
        if self.row.is_some() { return; }
        match name {
            "ul" | "ol" | "menu" => { self.lists.pop(); }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" => self.mark.clear(),
            _ => {}
        }
    }

    pub fn cell(&mut self) {
        let text = self.line.split_whitespace().collect::<Vec<_>>().join(" ");
        self.line.clear();
        if let Some(row) = &mut self.row {
            row.push(if self.marks { escaped(&text).replace('|', "\\|") } else { text });
        }
    }

    pub fn end_row(&mut self) {
        let Some(cells) = self.row.take() else { return };
        if cells.iter().all(String::is_empty) { return; }
        if !self.marks {
            return self.block(&cells.iter().filter(|cell| !cell.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" "), true);
        }
        self.block(&format!("| {} |", cells.join(" | ")), self.rows > 0);
        self.tight = true;
        if self.rows == 0 {
            self.block(&format!("|{}", " --- |".repeat(cells.len())), true);
        }
        self.rows += 1;
    }

    /// Preformatted text keeps its lines
    pub fn code(&mut self, text: &str) {
        self.end();
        let text = text.trim_matches('\n').trim_end();
        if self.row.is_some() || text.is_empty() {
            return self.line.push_str(text);
        }
        let text = if self.marks { fenced(text) } else { text.to_owned() };
        self.block(&text, false);
    }
}
