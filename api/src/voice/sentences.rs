//! Cuts an answer into spoken sentences while it is still being written. All pieces together say what
//! `spoken` says about the whole answer, wherever the text was split on its way here. Nothing is
//! released before later text can no longer change it.

use super::endings::{abbreviated, dense, settled, LEAST};
use super::spoken::{definition, divider, fence_line, line_text, rule, walk};
use unicode_segmentation::UnicodeSegmentation;

/// A line longer than this is only read at its end
const LINE: usize = 8 * 1024;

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
    /// The answer is complete
    pub fn finish(&mut self) -> Vec<Piece> {
        let mut out = Vec::new();
        if !self.line.is_empty() {
            self.end_line(&mut out);
        }
        if let Some((line, taken)) = self.header.take() {
            self.take_line(&line, taken, 0, &mut out);
        }
        self.release(0, 1, &mut out);
        out
    }
    fn end_line(&mut self, out: &mut Vec<Piece>) {
        let (line, taken) = (
            std::mem::take(&mut self.line),
            std::mem::take(&mut self.taken),
        );
        if let Some((head, taken)) = self.header.take() {
            self.table = divider(&line);
            if !self.table {
                self.take_line(&head, taken, line.len(), out);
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
            return;
        }
        if !text.contains('|') {
            self.table = false;
        }
        if self.fence.is_some() || self.table || rule(text) || definition(text) {
            return;
        }
        if text.contains('|') {
            self.header = Some((line, taken));
        } else {
            self.take_line(&line, taken, 0, out);
        }
    }
    /// Reads a whole line; `after` bytes were written after it
    fn take_line(&mut self, line: &str, mut taken: usize, after: usize, out: &mut Vec<Piece>) {
        self.cut(line, None, &mut taken, after, out);
        let (text, _) = walk(line_text(line), usize::MAX);
        self.ready.push_str(&text[taken.min(text.len())..]);
        self.ready.push('\n');
        self.release(after, LEAST, out);
    }
    /// Reads the sentences of a line that goes on
    fn open_line(&mut self, out: &mut Vec<Piece>) {
        let start = self.line.trim_start();
        let undecided = ["```", "~~~", "["].iter().any(|s| start.starts_with(s))
            || start.chars().all(|c| matches!(c, '`' | '~' | ' '));
        if self.fence.is_some()
            || self.table
            || undecided
            || self.line.len() > LINE
            || self.line.contains('|')
        {
            return;
        }
        let line = std::mem::take(&mut self.line);
        let mut taken = self.taken;
        self.cut(&line, Some(settled(&line)), &mut taken, 0, out);
        (self.line, self.taken) = (line, taken);
    }
    /// Takes the sentences of `line`; of one that goes on only its first `known` bytes are read
    fn cut(
        &mut self,
        line: &str,
        known: Option<usize>,
        taken: &mut usize,
        after: usize,
        out: &mut Vec<Piece>,
    ) {
        let part = line_text(&line[..known.unwrap_or(line.len())]);
        let (text, _) = walk(part, usize::MAX);
        if *taken >= text.len() {
            return;
        }
        let from = part.as_ptr() as usize - line.as_ptr() as usize;
        let ends = text
            .split_sentence_bound_indices()
            .map(|(at, s)| at + s.len());
        for end in ends.filter(|&e| e < text.len()) {
            // Only the next letter tells whether a full stop ends a sentence (Unicode UAX 29, SB8)
            let certain = known.is_none() || text[end..].contains(char::is_alphabetic);
            if end <= *taken || !certain || abbreviated(&text[..end]) {
                continue;
            }
            self.take(&text, end, taken);
            self.release(after + line.len() - from - walk(part, end).1, LEAST, out);
        }
        while let Some(end) = dense(&text[*taken..]).map(|end| end + *taken) {
            self.take(&text, end, taken);
            self.release(after + line.len() - from - walk(part, end).1, LEAST, out);
        }
    }
    fn take(&mut self, text: &str, end: usize, taken: &mut usize) {
        self.ready.push_str(&text[*taken..end]);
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
        let written = self.written.drain(..self.written.len() - rest).collect();
        out.push(Piece {
            written,
            said: said.join("\n"),
        });
        self.ready.clear();
    }
}
