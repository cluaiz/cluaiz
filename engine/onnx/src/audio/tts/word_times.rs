//! When each word of a text is heard. A voice that predicts how long each of its tokens sounds says so
//! exactly; nothing is recognized or guessed from the sound.
use std::sync::{Mutex, PoisonError};

/// A word of the text, which are its parts between spaces, counted from 0
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordTime {
    pub word: usize,
    /// From the beginning of the speech of this text
    pub start_ms: u32,
    pub end_ms: u32,
}

/// Where a speech puts the times of its words, before it hands on their sound
#[derive(Debug, Default)]
pub struct WordTimes(Mutex<Vec<WordTime>>);
impl WordTimes {
    /// The times that were not taken yet
    pub fn take(&self) -> Vec<WordTime> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
    pub(super) fn add(&self, times: Vec<WordTime>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend(times);
    }
}

/// Which word of the text each spoken word belongs to: "250" is one word and is read as several
pub(super) struct Places {
    /// The word of the text for each spoken word
    of: Vec<usize>,
    next: usize,
}
impl Places {
    /// `alone`: how many words each word of the text has when it is read alone. When the whole text is not
    /// read as its words are (a symbol between two numbers), the words are spread evenly
    pub fn new(alone: &[usize], spoken: usize) -> Self {
        let of = if alone.iter().sum::<usize>() == spoken {
            alone.iter().enumerate().flat_map(|(word, &n)| std::iter::repeat_n(word, n)).collect()
        } else {
            (0..spoken).map(|n| n * alone.len() / spoken).collect()
        };
        Self { of, next: 0 }
    }
    /// The times of the next phrase of `words` spoken words. The voice may have more or fewer (`spans`)
    pub fn times(&mut self, words: usize, spans: &[(f64, f64)]) -> Vec<WordTime> {
        let from = self.next;
        self.next += words;
        let mut times: Vec<WordTime> = Vec::new();
        for (n, &(start, end)) in spans.iter().enumerate() {
            let Some(&word) = self.of.get(from + n * words / spans.len()) else { break };
            let (start_ms, end_ms) = (start.max(0.0).round() as u32, end.max(0.0).round() as u32);
            match times.last_mut() {
                Some(last) if last.word == word => last.end_ms = end_ms,
                _ => times.push(WordTime { word, start_ms, end_ms }),
            }
        }
        times
    }
}

/// Tokens of one part of the phonemes: all, and those before its closing marks
pub(super) type Part = (usize, usize);

/// From where to where each part sounds, in frames. The first and the last token are the quiet around the
/// phrase, and `space` tokens stand between two parts. `None`: these are not the durations of this phrase
pub(super) fn spans(parts: &[Part], space: usize, frames: &[f32]) -> Option<Vec<(f64, f64)>> {
    let tokens: usize = parts.iter().map(|p| p.0).sum::<usize>() + space * parts.len().saturating_sub(1);
    if parts.is_empty() || frames.len() != tokens + 2 || frames.iter().any(|f| !f.is_finite() || *f < 0.0) {
        return None;
    }
    let long = |from: usize, n: usize| frames[from..from + n].iter().map(|&f| f64::from(f)).sum::<f64>();
    let (mut token, mut at, mut out) = (1, long(0, 1), Vec::with_capacity(parts.len()));
    for &(all, voiced) in parts {
        if voiced > 0 {
            out.push((at, at + long(token, voiced)));
        }
        let step = (all + space).min(frames.len() - token);
        at += long(token, step);
        token += step;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_sounds_without_its_mark_and_the_space() {
        // quiet, "ab,", space, "c", quiet
        let frames = [11.0, 2.0, 3.0, 5.0, 1.0, 4.0, 9.0];
        assert_eq!(spans(&[(3, 2), (1, 1)], 1, &frames), Some(vec![(11.0, 16.0), (22.0, 26.0)]));
        assert_eq!(spans(&[(3, 2), (2, 1)], 1, &frames), None, "one token too many");
        assert_eq!(spans(&[], 1, &[1.0, 1.0]), None);
        assert_eq!(spans(&[(1, 0), (1, 1)], 1, &[1.0, 2.0, 3.0, 4.0, 5.0]), Some(vec![(6.0, 10.0)]), "a mark alone");
    }

    #[test]
    fn a_number_read_as_several_words_is_one_word_of_the_text() {
        // "It has 250 rooms": it | has | two hundred fifty | rooms, in two phrases
        let mut places = Places::new(&[1, 1, 3, 1], 6);
        let word = |word, start_ms, end_ms| WordTime { word, start_ms, end_ms };
        assert_eq!(places.times(2, &[(0.0, 90.0), (100.0, 190.4)]), [word(0, 0, 90), word(1, 100, 190)]);
        let rest = [(200.0, 250.0), (260.0, 300.0), (310.0, 350.0), (360.0, 400.0)];
        assert_eq!(places.times(4, &rest), [word(2, 200, 350), word(3, 360, 400)]);
        assert_eq!(places.times(1, &[(0.0, 1.0)]), [], "no word is left");
    }

    #[test]
    fn a_text_that_is_read_otherwise_still_has_times_in_order() {
        // "5 - 3 = 2": the signs alone are no words, between the numbers they are
        let mut places = Places::new(&[1, 0, 1, 0, 1], 5);
        let spans: Vec<_> = (0..5).map(|n| (f64::from(n), f64::from(n) + 1.0)).collect();
        assert_eq!(places.times(5, &spans).iter().map(|t| t.word).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        let mut fewer = Places::new(&[1; 4], 4);
        assert_eq!(fewer.times(4, &spans[..2]).iter().map(|t| t.word).collect::<Vec<_>>(), [0, 2]);
    }
}
