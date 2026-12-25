//! What is transcribed while the user still talks, and which of it is shown. A recognizer hears a
//! recording as a whole, so each pass reads it from the start; the rules here decide when the next pass
//! is worth it, so that text comes early and the model is free when the turn ends.
use super::frames::{FRAME, RATE};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

/// A frame is quiet up to this level, and up to twice the level of the room
const QUIET: f32 = 0.007;
const OVER_ROOM: f32 = 2.0;
/// A room louder than this is taken for speech without a gap
const LOUDEST_ROOM: f32 = 0.03;
/// The level of the room is the quietest run of this many frames
const ROOM: usize = 3;
/// Recognizers invent words for less voice than this
const LEAST_VOICE: usize = RATE / 4 / FRAME;
/// Quiet this long after a word: the user may have finished. It is longer than the gap inside a word
const PAUSE: usize = 6 * FRAME;
/// Where a pass takes longer, the machine transcribes at pauses only
const SLOWEST: Duration = Duration::from_secs(2);

/// The recording so far, and where the voice in it ends
#[derive(Default)]
pub struct Ear {
    samples: Vec<i16>,
    levels: Vec<f32>,
}
impl Ear {
    pub fn hear(&mut self, more: &[i16]) {
        self.samples.extend_from_slice(more);
        for frame in self.samples[self.levels.len() * FRAME..].chunks_exact(FRAME) {
            let power: f32 = frame.iter().map(|&s| (f32::from(s) / 32768.0).powi(2)).sum();
            self.levels.push((power / FRAME as f32).sqrt());
        }
    }
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }
    fn loud(&self) -> impl DoubleEndedIterator<Item = bool> + ExactSizeIterator + '_ {
        let runs = self.levels.windows(ROOM).map(|run| run.iter().sum::<f32>() / ROOM as f32);
        let limit = QUIET.max(OVER_ROOM * runs.fold(LOUDEST_ROOM, f32::min));
        self.levels.iter().map(move |&level| level > limit)
    }
    /// Samples up to the end of the last frame with voice. Samples that fill no frame yet are quiet
    pub fn voice_end(&self) -> usize {
        self.loud().rposition(|loud| loud).map_or(0, |last| (last + 1) * FRAME)
    }
    fn voiced(&self) -> usize {
        self.loud().filter(|&loud| loud).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// The user talks: the text so far
    Quick,
    /// The user made a pause. If only quiet follows, this is the transcript of the turn
    Whole,
}
/// When the next pass begins
pub struct Plan {
    /// Between the beginnings of two passes at least
    every: Duration,
    /// Rest after a pass, for each second it took
    rest: f64,
    /// Samples the last pass read, and the last one at a pause
    read: usize,
    whole: usize,
    passes: u32,
    took: Option<Duration>,
    next: Option<Instant>,
}
impl Plan {
    /// `load`: percent of the time the model may work while the user talks
    pub fn new(every: Duration, load: u32) -> Self {
        let load = f64::from(load.clamp(1, 100));
        Self { every, rest: (100.0 - load) / load, read: 0, whole: 0, passes: 0, took: None, next: None }
    }
    /// The pass to begin now, or when to look again. Without either, only new sound changes anything
    pub fn next(&self, ear: &Ear, now: Instant) -> Result<Pass, Option<Instant>> {
        let end = ear.voice_end();
        if ear.voiced() < LEAST_VOICE {
            return Err(None);
        }
        if ear.samples.len() - end >= PAUSE {
            // What a quick pass read is not enough: its last word may have been cut
            return if self.whole < end { Ok(Pass::Whole) } else { Err(None) };
        }
        if self.read >= end || self.took.is_some_and(|took| took > SLOWEST) {
            return Err(None);
        }
        match self.next {
            Some(at) if at > now => Err(Some(at)),
            _ => Ok(Pass::Quick),
        }
    }
    pub fn done(&mut self, pass: Pass, read: usize, began: Instant, now: Instant) {
        self.read = read;
        if pass == Pass::Whole {
            self.whole = read;
        }
        let took = now - began;
        // The first one may have waited for the model to load
        if self.passes > 0 {
            self.took = Some(took);
        }
        self.passes += 1;
        let rest = if self.passes > 1 { took.mul_f64(self.rest) } else { Duration::ZERO };
        self.next = Some((began + self.every).max(now + rest));
    }
}

/// The text on the screen while the user talks. A word that was shown stays, unless two passes in a row
/// hear another one there; the end of a quick pass is held back, because the sound of its last word was
/// cut in the middle, and so is everything from the first word on that the model doubts, until it says it twice.
#[derive(Default)]
pub struct Caption {
    shown: Vec<String>,
    before: Vec<String>,
}
impl Caption {
    /// The new text to show, when it changed. `sure`: bytes of it that come before the first doubt
    pub fn hear<'a>(&mut self, text: &'a str, sure: usize, pass: Pass) -> Option<&'a str> {
        // Words as Unicode cuts them (UAX 29), so a script without spaces has words too
        let found: Vec<(usize, &str)> = text.unicode_word_indices().collect();
        let words: Vec<String> = found.iter().map(|(_, word)| word.to_lowercase()).collect();
        let alike = |other: &[String]| words.iter().zip(other).take_while(|(a, b)| a == b).count();
        let (agreed, fits) = (alike(&self.before), alike(&self.shown));
        let sure = match pass {
            Pass::Whole => words.len(),
            Pass::Quick => {
                let certain = found.iter().take_while(|(at, word)| at + word.len() <= sure).count();
                agreed.max(certain.min(words.len().saturating_sub(1)))
            }
        };
        let other = fits < self.shown.len();
        let twice = agreed > fits;
        self.before.clone_from(&words);
        if (other && pass == Pass::Quick && !twice) || (!other && sure == fits) || sure == 0 {
            return None;
        }
        self.shown = words[..sure].to_vec();
        let end = if sure == words.len() { text.len() } else { found[sure - 1].0 + found[sure - 1].1.len() };
        Some(text[..end].trim())
    }
}
