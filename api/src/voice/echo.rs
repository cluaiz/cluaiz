//! Whether a transcript only repeats what a loudspeaker has just said: the voice of the call, or a text the
//! App read aloud. The texts are compared letter by letter in their order, so it works in every language and
//! forgives small errors of the recognizer; no word is looked up. Kept is what the user may really have said:
//! a short answer, a sentence said after the voice had ended, and a quote inside a longer sentence.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
/// A transcript with fewer letters is never an echo: "yes" is an answer, also when the voice just said it
const LEAST: usize = 12;
/// From this many letters on, more of them may be wrong
const LONG: usize = 20;
/// Letters in a second of fast speech
const PER_SECOND: f64 = 25.0;
/// A loudspeaker and a room end later than the reports say
const TAIL: Duration = Duration::from_millis(400);
/// The most letters that are compared, about four minutes of speech
const MOST: usize = 4000;
/// Sentences that are remembered
const KEPT: usize = 64;

struct Line {
    sentence: u32,
    letters: Vec<char>,
    /// When it was heard. `None`: not yet
    from: Option<Instant>,
    until: Option<Instant>,
}
/// The sentences the call has given to its voice
#[derive(Default)]
pub struct Echo {
    lines: VecDeque<Line>,
}
/// What came out of the loudspeaker while something was recorded
#[derive(Default)]
pub struct Sounding {
    letters: Vec<char>,
    /// The letters that fit into the time both lasted
    room: f64,
    /// Texts the App read aloud, which it knows were heard then
    aloud: Vec<Vec<char>>,
}
impl Echo {
    pub fn says(&mut self, sentence: u32, text: &str) {
        self.lines.push_back(Line { sentence, letters: letters(text), from: None, until: None });
        while self.lines.len() > KEPT {
            self.lines.pop_front();
        }
    }
    /// `length` of a sentence was heard until `now`
    pub fn heard(&mut self, sentence: u32, now: Instant, length: Duration) {
        if let Some(line) = self.lines.iter_mut().rev().find(|l| l.sentence == sentence) {
            line.from.get_or_insert(now.checked_sub(length).unwrap_or(now));
            line.until = Some(now);
        }
    }
    /// What was heard during a recording
    pub fn during(&self, began: Instant, ended: Instant, aloud: &[String]) -> Sounding {
        let mut sounding = Sounding { aloud: aloud.iter().map(|t| letters(t)).collect(), ..Sounding::default() };
        let mut both = Duration::ZERO;
        for line in &self.lines {
            let (Some(from), Some(until)) = (line.from, line.until) else { continue };
            if until + TAIL >= began && from <= ended {
                sounding.letters.extend(&line.letters);
                both += (until.min(ended)).saturating_duration_since(from.max(began));
            }
        }
        sounding.room = (both + TAIL).as_secs_f64() * PER_SECOND;
        sounding
    }
}
impl Sounding {
    /// Whether `transcript` is nothing but a part of it
    pub fn holds(&self, transcript: &str) -> bool {
        let said = letters(transcript);
        let weight: usize = said.iter().map(|&c| weight(c)).sum();
        if weight < LEAST || said.len() > MOST {
            return false;
        }
        let wrong = if weight < LONG { said.len() / 4 } else { said.len() * 3 / 10 };
        let fits = weight as f64 <= self.room;
        (fits && distance(&said, &self.letters) <= wrong) || self.aloud.iter().any(|text| distance(&said, text) <= wrong)
    }
}
/// Only what is heard: no case, no signs, no spaces
fn letters(text: &str) -> Vec<char> {
    let all: Vec<char> = text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect();
    all[all.len().saturating_sub(MOST)..].to_vec()
}
/// One sign of a script that writes syllables or words holds as much sound as a few letters
fn weight(c: char) -> usize {
    if matches!(c, '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}') { 3 } else { 1 }
}
/// The fewest changes that make `said` a part of `text`; where the part begins and ends costs nothing
fn distance(said: &[char], text: &[char]) -> usize {
    let mut row = vec![0; text.len() + 1];
    for (i, a) in said.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in text.iter().enumerate() {
            let changed = corner + usize::from(a != b);
            corner = row[j + 1];
            row[j + 1] = changed.min(corner + 1).min(row[j] + 1);
        }
    }
    row.into_iter().min().unwrap_or(said.len())
}
