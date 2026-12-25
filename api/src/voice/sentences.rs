//! Cuts an answer into spoken sentences while it is still being written. All pieces together say what
//! `spoken` says about the whole answer, wherever the text was split on its way here. Nothing is
//! released before later text can no longer change it.

use super::endings::{abbreviated, dense, pause, settled, LEAST};
use super::spoken::{definition, divider, fence_line, in_divider, line_text, rule, walk};
use unicode_segmentation::UnicodeSegmentation;

/// Each reading starts at the beginning of the line. One longer than this is read again only after it
/// has grown by `STEP`, so its cost stays small
const LINE: usize = 8 * 1024;
const STEP: usize = LINE / 8;

#[derive(Debug, PartialEq)]
pub struct Piece {
    /// The answer as it was written, from the end of the last piece on
    pub written: String,
    /// What is read aloud of it
    pub said: String,
}
#[derive(Default)]
pub struct Sentences {
    fence: Option<(char, usize)>,
    table: bool,
    /// A whole line with `|`, and how much of it was taken: the next line tells whether it is the head
    /// of a table
    header: Option<(String, usize)>,
    line: String,
    /// How long the current line was when it was read last
    read: usize,
    /// Bytes of the current line's spoken text that were taken
    taken: usize,
    /// Spoken text that is not released yet
    ready: String,
    /// Written text that is not released yet
    written: String,
}
impl Sentences {
    pub fn push(&mut self, text: &str) -> Vec<Piece> {
        let mut out = Vec::new();
        for part in text.split_inclusive('\n') {
            self.written.push_str(part);
            self.line.push_str(part);
            if part.ends_with('\n') {
                self.end_line(&mut out);
            } else if part.contains(|c: char| !c.is_ascii_graphic()) {
                self.open_line(&mut out);
            }
        }
        out
    }
    /// For a first sentence that takes long: its words up to the last comma or mark like it, when they are
    /// enough to be read alone
    pub fn clause(&mut self) -> Vec<Piece> {
        let mut out = Vec::new();
        if self.closed() {
            return out;
        }
        let line = std::mem::take(&mut self.line);
        let mut taken = self.taken;
        let part = line_text(&line[..settled(&line)]);
        let (text, _) = walk(part, usize::MAX);
        if let Some(end) = text.get(taken..).and_then(pause).map(|end| end + taken) {
            self.take(&text, end, &mut taken);
            let from = part.as_ptr() as usize - line.as_ptr() as usize;
            self.release(line.len().saturating_sub(from + walk(part, end).1), LEAST, &mut out);
        }
        (self.line, self.taken) = (line, taken);
        out
    }
    /// The answer is complete
    pub fn finish(&mut self) -> Vec<Piece> {
        let mut out = Vec::new();
        if !self.line.is_empty() {
            self.end_line(&mut out);
        }
        self.take_header(0, &mut out);
        self.release(0, 1, &mut out);
        out
    }
    /// After `finish`: what was written after the last piece and is not read aloud, such as a code block
    pub fn rest(&mut self) -> String {
        std::mem::take(&mut self.written)
    }
    fn end_line(&mut self, out: &mut Vec<Piece>) {
        let (line, taken) = (
            std::mem::take(&mut self.line),
            std::mem::take(&mut self.taken),
        );
        self.read = 0;
        if self.header.is_some() {
            self.table = divider(&line);
            if self.table {
                // What stands before the first `|` was read (`head`)
                self.header = None;
                self.ready.push('\n');
            } else {
                self.take_header(line.len(), out);
            }
        }
        let text = line.trim();
        if let Some((mark, length, rest)) = fence_line(text) {
            match self.fence {
                None => self.fence = Some((mark, length)),
                Some((open, least)) if open == mark && length >= least && rest.is_empty() => {
                    self.fence = None
                }
                Some(_) => {}
            }
            self.table = false;
            return;
        }
        if !text.contains('|') {
            self.table = false;
        }
        if self.fence.is_some() || self.table || rule(text) || definition(text) {
            return;
        }
        if text.contains('|') {
            let mut taken = taken;
            self.head(&line, &mut taken, out);
            self.header = Some((line, taken));
        } else {
            self.take_line(&line, taken, 0, out);
        }
    }
    /// The line that waited is no head of a table
    fn take_header(&mut self, after: usize, out: &mut Vec<Piece>) {
        if let Some((line, taken)) = self.header.take() {
            self.take_line(&line, taken, after, out);
        }
    }
    /// Reads the sentences before the first `|` of a whole line. When the text comes slowly they are
    /// released before the `|` is there, so they are read in every case, also before a table
    fn head(&mut self, line: &str, taken: &mut usize, out: &mut Vec<Piece>) {
        if undecided(line) {
            return;
        }
        let known = settled(line.split('|').next().unwrap_or_default());
        // A sentence may end right there. Whether it does depends on the next letter
        let next = line[known..].chars().next();
        let next = next.filter(|c| c.is_alphabetic()).unwrap_or('A');
        self.cut(line, Some((known, Some(next))), taken, 0, out);
    }
    /// What `head` reads of the head of a table
    pub(super) fn before_table(line: &str) -> String {
        let (mut s, mut out) = (Self::default(), Vec::new());
        s.written.push_str(line);
        s.head(line, &mut 0, &mut out);
        s.release(0, 1, &mut out);
        let said: Vec<_> = out.into_iter().map(|p| p.said).collect();
        said.join(" ")
    }
    /// Reads a whole line; `after` bytes were written after it
    fn take_line(&mut self, line: &str, mut taken: usize, after: usize, out: &mut Vec<Piece>) {
        self.cut(line, None, &mut taken, after, out);
        let (text, _) = walk(line_text(line), usize::MAX);
        self.ready.push_str(text.get(taken..).unwrap_or_default());
        self.ready.push('\n');
        self.release(after, LEAST, out);
    }
    /// Reads the sentences of a line that goes on
    fn open_line(&mut self, out: &mut Vec<Piece>) {
        if self.header.is_some() {
            // Nothing of this line is read before the line that waits
            if in_divider(&self.line) {
                return;
            }
            self.take_header(self.line.len(), out);
        }
        let late = self.line.len() > LINE && self.line.len() < self.read + STEP;
        if late || self.closed() {
            return;
        }
        let line = std::mem::take(&mut self.line);
        let mut taken = self.taken;
        self.read = line.len();
        self.cut(&line, Some((settled(&line), None)), &mut taken, 0, out);
        (self.line, self.taken) = (line, taken);
    }
    /// Whether nothing of the open line may be read before its end
    fn closed(&self) -> bool {
        self.header.is_some()
            || self.fence.is_some()
            || self.table
            || undecided(&self.line)
            || self.line.contains('|')
    }
    /// Takes the sentences of `line`; of one that goes on only its first bytes are read, and `next` is the
    /// letter after them when it is known
    fn cut(
        &mut self,
        line: &str,
        known: Option<(usize, Option<char>)>,
        taken: &mut usize,
        after: usize,
        out: &mut Vec<Piece>,
    ) {
        let (known, next) = known.map_or((line.len(), None), |(known, next)| (known, next));
        let whole = known == line.len();
        let part = line_text(&line[..known]);
        let (mut text, _) = walk(part, usize::MAX);
        let length = text.len();
        if *taken >= length {
            return;
        }
        if let Some(next) = next {
            if line[..known].ends_with(char::is_whitespace) {
                text.push(' ');
            }
            text.push(next);
        }
        let from = part.as_ptr() as usize - line.as_ptr() as usize;
        let ends = text
            .split_sentence_bound_indices()
            .map(|(at, s)| at + s.len());
        for end in ends.filter(|&e| e < text.len()).map(|e| e.min(length)) {
            // Only the next letter tells whether a full stop ends a sentence (Unicode UAX 29, SB8)
            let certain = whole || text[end..].contains(char::is_alphabetic);
            if end <= *taken || !certain || abbreviated(&text[..end]) {
                continue;
            }
            self.take(&text, end, taken);
            let read = from + walk(part, end).1;
            self.release(after + line.len().saturating_sub(read), LEAST, out);
        }
        while let Some(end) = text.get(*taken..length).and_then(dense).map(|e| e + *taken) {
            self.take(&text, end, taken);
            let read = from + walk(part, end).1;
            self.release(after + line.len().saturating_sub(read), LEAST, out);
        }
    }
    fn take(&mut self, text: &str, end: usize, taken: &mut usize) {
        self.ready
            .push_str(text.get(*taken..end).unwrap_or_default());
        *taken = end;
    }
    /// Hands on what is ready, except the last `rest` written bytes, when it has `least` letters
    fn release(&mut self, rest: usize, least: usize, out: &mut Vec<Piece>) {
        if self
            .ready
            .chars()
            .filter(|c| c.is_alphanumeric())
            .nth(least - 1)
            .is_none()
        {
            return;
        }
        let lines = self
            .ready
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "));
        let said: Vec<_> = lines
            .filter(|l| l.contains(char::is_alphanumeric))
            .collect();
        let mut end = self.written.len().saturating_sub(rest);
        while !self.written.is_char_boundary(end) {
            end -= 1;
        }
        let written = self.written.drain(..end).collect();
        out.push(Piece {
            written,
            said: said.join("\n"),
        });
        self.ready.clear();
    }
}
/// Whether the start of a line leaves open what it is: a code block, or the target of a link
fn undecided(line: &str) -> bool {
    let start = line.trim_start();
    ["```", "~~~", "["].iter().any(|s| start.starts_with(s))
        || start.chars().all(|c| matches!(c, '`' | '~' | ' '))
}
