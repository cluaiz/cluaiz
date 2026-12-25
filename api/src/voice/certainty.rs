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
/// Speech rises and falls by 70 dB in a quiet room and by 6.5 dB in noise as loud as itself (made-up voices,
/// 2026-12-23). A fan, a hum or hiss stays within 1 dB, and a recognizer writes "you" or "thank you" for it
const STEADY_DB: f64 = 3.0;
/// Frames of 32 ms from which the rise and fall can be judged. A short word is not
const STEADY_FRAMES: usize = 16;

/// Nobody spoke: silence, a touch, or a sound in which the recognizer found no words
pub fn speechless(pcm: &[i16], text: &str) -> bool {
    let text = text.trim();
    pcm.len() < MIN_SAMPLES
        || loudest(pcm) < SILENCE_RMS
        || steady(pcm)
        || !text.chars().any(char::is_alphanumeric)
        || annotation(text)
}
/// Somebody spoke, and the text cannot be what was said
pub fn garbled(pcm: &[i16], text: &str) -> bool {
    text.trim().chars().count() > MAX_CHARS_PER_SECOND * (pcm.len() / RATE + 1)
}
fn power(frame: &[i16]) -> f64 {
    frame.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / frame.len() as f64
}
fn loudest(pcm: &[i16]) -> f64 {
    pcm.chunks(FRAME).map(power).fold(0.0, f64::max).sqrt()
}
/// One noise that never changes its loudness. The loudest twentieth is left out: a click is no speech
fn steady(pcm: &[i16]) -> bool {
    let mut frames: Vec<f64> = pcm.chunks_exact(FRAME).map(power).collect();
    if frames.len() < STEADY_FRAMES {
        return false;
    }
    frames.sort_by(f64::total_cmp);
    let (quiet, loud) = (frames[frames.len() / 10], frames[(frames.len() - 1) * 19 / 20]);
    10.0 * ((loud + 1.0) / (quiet + 1.0)).log10() < STEADY_DB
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
