//! How much of a text is made in one run of the voice. A whole sentence sounds best: the voice then says it
//! with one melody and makes the pauses at its commas itself. When someone listens already, the first run
//! must be short enough, so a slow machine begins with the first part of the sentence.
use super::reading::Chunk;
use std::{
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{Duration, Instant},
};

/// Nanoseconds this machine needs for one letter, from the runs before; 0: no run yet
static PACE: AtomicU64 = AtomicU64::new(0);
/// The quiet that a voice makes around each phrase costs as much as about this many letters
const AROUND: usize = 10;
/// The first sound may take this long
const FIRST: Duration = Duration::from_millis(400);
/// Part of the sound that waits which the next run may use up
const SAFE: f64 = 0.7;

pub(super) struct Phrasing {
    listens: bool,
    /// When the first sound was handed on
    began: Option<Instant>,
}
impl Phrasing {
    /// `listens`: the sound is played while the rest is made
    pub fn new(listens: bool) -> Self {
        Self { listens, began: None }
    }
    /// The letters the next run may have, when `made` of the speech is there
    pub fn room(&self, made: Duration) -> usize {
        if !self.listens {
            return usize::MAX;
        }
        let time = match self.began {
            None => FIRST,
            Some(began) => made.saturating_sub(began.elapsed()).mul_f64(SAFE),
        };
        letters(time, PACE.load(Relaxed))
    }
    /// A run made `letters`
    pub fn made(&mut self, letters: usize, took: Duration) {
        self.began.get_or_insert_with(Instant::now);
        let now = took.as_nanos() as u64 / (letters + AROUND) as u64;
        let before = PACE.load(Relaxed);
        PACE.store(if before == 0 { now } else { (before + now) / 2 }.max(1), Relaxed);
    }
}
fn letters(time: Duration, pace: u64) -> usize {
    let all = (time.as_nanos() as u64).checked_div(pace).unwrap_or(0) as usize;
    all.saturating_sub(AROUND)
}

/// The next phrase of `rest` and how many of its chunks it has: at least one, and more while they belong
/// together (`joins`), need no more than `room` letters and are no longer than `most`
pub(super) fn phrase(rest: &[Chunk], room: usize, most: usize, joins: impl Fn(&Chunk) -> bool) -> (Chunk, usize) {
    let size = |c: &Chunk| c.text.chars().count();
    let mut letters = size(&rest[0]);
    let mut n = 1;
    while n < rest.len() && joins(&rest[n - 1]) && letters + 1 + size(&rest[n]) <= room.min(most) {
        letters += 1 + size(&rest[n]);
        n += 1;
    }
    let text = rest[..n].iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
    (Chunk { text, pause_after_ms: rest[n - 1].pause_after_ms }, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks() -> Vec<Chunk> {
        [("Yes ,", 120), ("you can go there today ,", 120), ("and come back .", 280), ("Bye .", 280)]
            .map(|(text, pause_after_ms)| Chunk { text: text.into(), pause_after_ms })
            .into()
    }
    fn first(room: usize, most: usize) -> (String, u32, usize) {
        let (phrase, n) = phrase(&chunks(), room, most, |c| c.pause_after_ms < 200);
        (phrase.text, phrase.pause_after_ms, n)
    }

    #[test]
    fn a_sentence_is_one_phrase_when_there_is_time() {
        assert_eq!(first(usize::MAX, 140), ("Yes , you can go there today , and come back .".into(), 280, 3));
        assert_eq!(first(35, 140), ("Yes , you can go there today ,".into(), 120, 2));
        assert_eq!(first(usize::MAX, 35).2, 2, "never longer than a voice can say well");
        assert_eq!(first(0, 140), ("Yes ,".into(), 120, 1), "a slow machine begins with the first part");
    }

    #[test]
    fn a_slow_machine_gets_fewer_letters() {
        let ms = Duration::from_millis;
        assert_eq!(letters(ms(400), 0), 0, "the speed is not known yet");
        assert_eq!(letters(ms(400), 5_000_000), 70);
        assert_eq!(letters(ms(400), 40_000_000), 0);
        assert_eq!(Phrasing::new(false).room(ms(0)), usize::MAX, "nobody waits for a file");
    }
}
