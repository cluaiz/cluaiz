//! Cuts an answer into spoken sentences while it is still being written. All pieces together say what
//! `spoken` says about the whole answer, wherever the text was split on its way here. Nothing is
//! released before later text can no longer change it.

use super::spoken::{definition, divider, fence_line, line_text, rule, walk};

/// Letters and digits a piece has at least: shorter ones are spoken with the next, a voice reads a
/// single word badly
const LEAST: usize = 12;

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
    fn take_line(&mut self, line: &str, taken: usize, after: usize, out: &mut Vec<Piece>) {
        let (text, _) = walk(line_text(line), usize::MAX);
        self.ready.push_str(&text[taken.min(text.len())..]);
        self.ready.push('\n');
        self.release(after, LEAST, out);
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
