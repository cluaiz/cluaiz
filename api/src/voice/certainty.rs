//! Whether a finished transcript is sure enough to answer. The recognizers return text without a
//! confidence value, so this checks the recording and the shape of the text, never its words: it
//! is the same for every language. A wrong word in clear speech is not found here.
use super::frames::{FRAME, RATE};
/// Loudest 32 ms below about -54 dBFS: a muted or disconnected microphone, not a quiet voice
const SILENCE_RMS: f64 = 65.0;
/// Shorter than one syllable: the button was only touched
const MIN_SAMPLES: usize = RATE / 10;
/// Fast speech stays under 30 characters a second; a recognizer stuck in a loop writes far more
const MAX_CHARS_PER_SECOND: usize = 50;

pub fn uncertain(pcm: &[i16], text: &str) -> bool {
    let text = text.trim();
    let seconds = pcm.len() / RATE + 1;
    pcm.len() < MIN_SAMPLES
        || loudest(pcm) < SILENCE_RMS
        || !text.chars().any(char::is_alphanumeric)
        || annotation(text)
        || text.chars().count() > MAX_CHARS_PER_SECOND * seconds
}
fn loudest(pcm: &[i16]) -> f64 {
    pcm.chunks(FRAME)
        .map(|f| {
            let power: f64 = f.iter().map(|&s| f64::from(s).powi(2)).sum();
            (power / f.len() as f64).sqrt()
        })
        .fold(0.0, f64::max)
}
/// Recognizers write sounds that are not speech as one bracketed note, such as `[Music]`
fn annotation(text: &str) -> bool {
    [('[', ']'), ('(', ')'), ('（', '）'), ('［', '］')]
        .iter()
        .any(|&(open, close)| {
            text.strip_prefix(open)
                .and_then(|t| t.strip_suffix(close))
                .is_some_and(|inside| !inside.contains(open))
        })
}
