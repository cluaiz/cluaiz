//! The answer as a spoken turn hears it while the model writes. Speech cannot be taken back, so text
//! that may be thinking or a tool call is held until that is certain. The text given out is also the
//! reply of the turn; of a stopped turn the chat log holds what the voice handed on (`given`). Text chats do
//! not use this.
use cluaiz_core::tool_calls::{CLOSE, OPEN};

/// An unknown tag at the start of an answer is looked for in this many bytes
const TAG: usize = 32;
/// How far its closing mark is looked for. The answer is not heard meanwhile, and `[laughs]` or `<br>` has
/// none. Longer when the model was asked to think, because then it is probably thinking
const BLOCK: usize = 400;
const THINKING: usize = 8 * 1024;

/// Text that is left out
enum Block {
    /// Until this mark, or to the end of the answer
    Closes(String),
    /// Begins with a tag the Engine does not know. It is thinking only when the tag is closed in time
    Unknown(String),
}
pub struct Listener {
    /// The marks around the model's thinking, when they are known
    marks: Option<(String, String)>,
    /// The model was asked to think, and no mark of it was seen yet: the text may be thinking whose
    /// start mark is missing
    unsure: bool,
    /// Bytes in which an unknown tag must be closed
    limit: usize,
    /// Nothing was given out or left out yet
    at_start: bool,
    held: String,
    block: Option<Block>,
    shown: bool,
}
impl Listener {
    pub fn new(start: Option<&str>, end: Option<&str>, thinks: bool) -> Self {
        let marks = start
            .zip(end)
            .filter(|(s, e)| !s.is_empty() && !e.is_empty());
        let marks = marks.map(|(s, e)| (s.to_owned(), e.to_owned()));
        Self {
            unsure: thinks && marks.is_some(),
            marks,
            limit: if thinks { THINKING } else { BLOCK },
            at_start: true,
            held: String::new(),
            block: None,
            shown: false,
        }
    }
    /// Takes what the model wrote and returns what is certain to be answer
    pub fn push(&mut self, text: &str) -> String {
        self.held.push_str(text);
        let mut out = String::new();
        while self.step(&mut out) {}
        self.trimmed(out)
    }
    /// The model has ended. `stopped`: it was cut off, so nobody knows what the text held here is
    pub fn finish(&mut self, stopped: bool) -> String {
        if stopped {
            self.held.clear();
            return String::new();
        }
        let mut out = String::new();
        (self.unsure, self.at_start) = (false, false);
        if let Some(Block::Unknown(_)) = self.block {
            // Never closed: ordinary text that begins with a bracket
            self.block = None;
        }
        while self.step(&mut out) {}
        if self.block.is_none() {
            out.push_str(&self.held);
        }
        self.held.clear();
        self.trimmed(out)
    }
    /// The model made a call and will go on with its result. What it wrote before the call is answer; the
    /// call itself, of which the end may not have been pushed, is left out
    pub fn called(&mut self) -> String {
        let mut out = String::new();
        self.at_start = false;
        if let Some(Block::Unknown(_)) = self.block {
            self.block = None;
        }
        while self.step(&mut out) {}
        if self.block.is_none() {
            out.push_str(&self.held);
        }
        self.held.clear();
        self.block = None;
        self.at_start = true;
        self.trimmed(out)
    }
    fn trimmed(&mut self, out: String) -> String {
        let out = if self.shown { &out } else { out.trim_start() };
        self.shown |= !out.is_empty();
        out.to_owned()
    }
    /// Decides about the start of `held`. `false`: more text is needed
    fn step(&mut self, out: &mut String) -> bool {
        if let Some(Block::Closes(close) | Block::Unknown(close)) = &self.block {
            let unknown = matches!(self.block, Some(Block::Unknown(_)));
            let at = self.held.find(close.as_str());
            let Some(at) = at.filter(|&at| !unknown || at <= self.limit) else {
                if !unknown {
                    let keep = partial(&self.held, &[close.as_str()]);
                    self.held.drain(..self.held.len() - keep);
                } else if self.held.len() >= self.limit + close.len() {
                    self.block = None;
                    return true;
                }
                return false;
            };
            self.held.drain(..at + close.len());
            self.block = None;
            return true;
        }
        if self.at_start {
            match self.unknown_tag() {
                None => return false,
                Some(None) => self.at_start = false,
                Some(Some(close)) => {
                    self.at_start = false;
                    self.block = Some(Block::Unknown(close));
                    return true;
                }
            }
        }
        let (start, end) = self
            .marks
            .as_ref()
            .map_or(("", ""), |(s, e)| (s.as_str(), e.as_str()));
        let marks = [start, end, OPEN];
        let found = marks
            .iter()
            .filter(|m| !m.is_empty())
            .filter_map(|m| self.held.find(m).map(|at| (at, *m)))
            .min_by_key(|(at, m)| (*at, std::cmp::Reverse(m.len())));
        let Some((at, mark)) = found else {
            if !self.unsure {
                let keep = partial(&self.held, &marks);
                out.extend(self.held.drain(..self.held.len() - keep));
            }
            return false;
        };
        let (length, thinking, ends) = (mark.len(), mark == start, mark == end);
        let close = if thinking { end } else { CLOSE }.to_owned();
        // Before an end mark without a start mark stands thinking. When the model was not asked to
        // think, that text was given out already and stays in the reply
        if !(ends && !thinking && self.unsure) {
            out.push_str(&self.held[..at]);
        }
        self.held.drain(..at + length);
        if thinking || ends {
            self.unsure = false;
        }
        if thinking || !ends {
            self.block = Some(Block::Closes(close));
        }
        true
    }
    /// The closing mark of an unknown tag the answer begins with (`<thought>`, `[THINK]`), `Some(None)`
    /// when it begins with something else, `None` while that is open
    fn unknown_tag(&self) -> Option<Option<String>> {
        let text = self.held.trim_start();
        let known = self
            .marks
            .iter()
            .flat_map(|(s, e)| [s.as_str(), e.as_str()]);
        for mark in known.chain([OPEN]) {
            if text.starts_with(mark) {
                return Some(None);
            }
            if mark.starts_with(text) {
                return None;
            }
        }
        let close = match text.chars().next()? {
            '<' => '>',
            '[' => ']',
            _ => return Some(None),
        };
        let Some(end) = text.find(close) else {
            let open = text.len() < TAG && !text.contains(char::is_whitespace);
            return if open { None } else { Some(None) };
        };
        let name = &text[1..end];
        if name.is_empty() || name.starts_with('/') || name.contains(char::is_whitespace) {
            return Some(None);
        }
        Some(Some(format!("{}/{name}{close}", &text[..1])))
    }
}
/// Bytes at the end of `text` that may be the start of one of `marks`
fn partial(text: &str, marks: &[&str]) -> usize {
    let ends = |mark: &&str| {
        (1..mark.len())
            .rev()
            .filter(|&n| mark.is_char_boundary(n))
            .find(|&n| text.ends_with(&mark[..n]))
    };
    marks.iter().filter_map(ends).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is heard of `raw`, the same in pieces of any size
    #[track_caller]
    fn hears(marks: Option<(&str, &str)>, thinks: bool, raw: &str, heard: &str) {
        let letters: Vec<char> = raw.chars().collect();
        for step in 1..=letters.len().max(1) {
            let mut l = Listener::new(marks.map(|m| m.0), marks.map(|m| m.1), thinks);
            let mut all = String::new();
            for part in letters.chunks(step) {
                all.push_str(&l.push(&part.iter().collect::<String>()));
            }
            all.push_str(&l.finish(false));
            assert_eq!(all, heard, "{step} characters at a time: {raw}");
        }
    }
    const KNOWN: Option<(&str, &str)> = Some(("<think>", "</think>"));

    #[test]
    fn thinking_is_never_heard() {
        for (marks, thinks) in [(KNOWN, true), (KNOWN, false), (None, true), (None, false)] {
            hears(
                marks,
                thinks,
                "<think>Hidden plan.</think>\n\nIt is noon.",
                "It is noon.",
            );
            hears(
                marks,
                thinks,
                "<thought>Hidden plan.</thought>It is noon.",
                "It is noon.",
            );
            hears(
                marks,
                thinks,
                "\n[THINK]Hidden plan.[/THINK]\nIt is noon.",
                "It is noon.",
            );
            hears(marks, thinks, "It is noon.", "It is noon.");
            hears(marks, thinks, "", "");
        }
        hears(
            KNOWN,
            true,
            "Let me look.<think>Hidden plan.</think> It is noon.",
            "Let me look. It is noon.",
        );
        hears(
            KNOWN,
            false,
            "It is<think>one</think> noon<think>two</think>.",
            "It is noon.",
        );
        hears(KNOWN, false, "<think>Hidden plan. It is", "");
        hears(
            Some(("<|channel>thought", "<channel|>")),
            false,
            "<|channel>thought\nPlan.<channel|>It is noon.",
            "It is noon.",
        );
    }
    #[test]
    fn an_end_mark_alone_closes_thinking_when_the_model_was_asked_to_think() {
        hears(
            KNOWN,
            true,
            "Hidden plan.</think>It is noon.",
            "It is noon.",
        );
        // Not asked to think: this was heard before the mark came, so it stays in the reply
        hears(
            KNOWN,
            false,
            "Hidden plan.</think> It is noon.",
            "Hidden plan. It is noon.",
        );
    }
    #[test]
    fn a_tool_call_is_not_heard() {
        for marks in [KNOWN, None] {
            hears(
                marks,
                false,
                "I look. <tool_call>{\"name\":\"x\"}</tool_call>It is noon.",
                "I look. It is noon.",
            );
            hears(marks, false, "<tool_call>{\"name\":\"x\"}</tool_call>", "");
            hears(marks, false, "I look. <tool_call>{\"name\"", "I look. ");
        }
    }
    #[test]
    fn the_answer_goes_on_after_a_call_whose_end_was_not_pushed() {
        for marks in [KNOWN, None] {
            for call in ["<tool_call>{\"name\":\"x\"}", "<tool_call>{\"name\":\"x\"}</tool_call>", "<tool_call>", ""] {
                let mut l = Listener::new(marks.map(|m| m.0), marks.map(|m| m.1), false);
                let mut heard: String = format!("I start it. {call}").chars().map(|c| l.push(&c.to_string())).collect();
                heard.push_str(&l.called());
                assert_eq!(heard, "I start it. ", "{call}");
                assert_eq!(l.push("<think>Plan.</think>It runs"), "It runs", "{call}");
            }
        }
    }
    #[test]
    fn text_with_brackets_is_heard() {
        for text in [
            "a < b and c > d",
            "<b>Bold and",
            "[page](https://x.test) is good.",
            "[1] is",
            "< 5 of them",
            "[",
            "<think",
            "It is <",
            "[a b] c",
            "</b> c",
        ] {
            hears(KNOWN, false, text, text);
            hears(None, false, text, text);
        }
    }
    #[test]
    fn an_answer_is_heard_at_once() {
        let mut l = Listener::new(Some("<think>"), Some("</think>"), false);
        assert_eq!(
            (l.push("It is"), l.push(" noon <").as_str()),
            ("It is".into(), " noon ")
        );
        // Asked to think, but no mark of it: held until it is known what the text is
        let mut l = Listener::new(Some("<think>"), Some("</think>"), true);
        assert_eq!(
            (l.push("It is"), l.finish(false)),
            (String::new(), "It is".into())
        );
        let mut l = Listener::new(Some("<think>"), Some("</think>"), true);
        assert_eq!(
            (l.push("<think>a</think>"), l.push("It is")),
            (String::new(), "It is".into())
        );
    }
    #[test]
    fn a_bracket_that_never_closes_hides_no_mark() {
        hears(KNOWN, false, "[<think>PLAN", "[");
        hears(KNOWN, true, "[<think>PLAN", "[");
        hears(None, false, "[<tool_call>{", "[");
    }
    #[test]
    fn an_unknown_block_may_be_empty_or_begin_like_a_link() {
        for thinks in [true, false] {
            hears(None, thinks, "[THINK][/THINK]It is noon.", "It is noon.");
            hears(
                None,
                thinks,
                "[THINK](Greet first.) Then tell.[/THINK]It is noon.",
                "It is noon.",
            );
            hears(
                None,
                thinks,
                "[THINK]: Greet.[/THINK]It is noon.",
                "It is noon.",
            );
            hears(None, thinks, "[page][1] is good.", "[page][1] is good.");
        }
    }
    #[test]
    fn an_opening_word_in_brackets_delays_the_answer_only_a_little() {
        for start in ["[laughs] ", "[Note] ", "<br>", "[page](https://x.test) "] {
            let all = format!("{start}{}", "It is noon now. ".repeat(40));
            hears(None, false, &all, &all);
            let mut l = Listener::new(None, None, false);
            let heard: String = all[..500].chars().map(|c| l.push(&c.to_string())).collect();
            assert!(heard.starts_with(start), "{start}: {heard}");
        }
        // A model that was asked to think may think for longer under a mark the Engine does not know
        let plan = "I should greet. ".repeat(60);
        hears(
            None,
            true,
            &format!("<thought>{plan}</thought>It is noon."),
            "It is noon.",
        );
        let mut l = Listener::new(None, None, true);
        let heard: String = "[Note] "
            .chars()
            .chain("It is noon. ".repeat(800).chars())
            .map(|c| l.push(&c.to_string()))
            .collect();
        assert!(heard.starts_with("[Note] It"), "never heard");
    }
    #[test]
    fn a_stopped_turn_keeps_only_what_was_given_out() {
        for (marks, thinks, text, given) in [
            (KNOWN, true, "I should greet", ""),
            (None, false, "<thought>I should greet", ""),
            (KNOWN, false, "It is <thi", "It is "),
        ] {
            let mut l = Listener::new(marks.map(|m| m.0), marks.map(|m| m.1), thinks);
            assert_eq!(
                (l.push(text), l.finish(true)),
                (given.to_owned(), String::new())
            );
        }
    }
}
