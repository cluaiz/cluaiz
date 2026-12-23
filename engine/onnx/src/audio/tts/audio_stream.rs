//! Hands a voice's audio on while the rest is still being made.
use anyhow::Result;

/// Receives each part of the audio as soon as it is final, as a WAV data URI. `false` means that
/// nobody listens any more: the synthesis ends there with [`SpeechStopped`].
pub type AudioSink<'a> = &'a mut (dyn FnMut(String) -> bool + Send);

/// The listener left. The model is healthy, so its owner keeps it loaded.
#[derive(Debug)]
pub struct SpeechStopped;

impl std::fmt::Display for SpeechStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Speech request cancelled")
    }
}
impl std::error::Error for SpeechStopped {}
impl SpeechStopped {
    /// Loading the voice again after such an error would only delay the next answer of a call.
    pub fn caused(error: &anyhow::Error) -> bool {
        error.downcast_ref::<Self>().is_some()
    }
}

/// Sends the part of the audio that later phrases can no longer change. Joining the next phrase
/// may trim the quiet end of the audio or blend its last samples, so that end is held back until
/// the next phrase (or the end of the text).
pub(super) struct AudioStream<'a> {
    sink: Option<AudioSink<'a>>,
    sample_rate: usize,
    sent: usize,
}

/// Samples blended when two phrases join without a pause (reading::append_audio)
const JOIN_OVERLAP: usize = 120;
/// Below this level a sample may count as the silence a later join trims
const QUIET_LEVEL: f32 = 0.005;

impl<'a> AudioStream<'a> {
    pub(super) fn new(sink: Option<AudioSink<'a>>, sample_rate: usize) -> Self {
        Self { sink, sample_rate, sent: 0 }
    }

    pub(super) fn settled(&mut self, all: &[f32]) -> Result<()> {
        let quiet_end = all.iter().rev().take_while(|v| v.abs() <= QUIET_LEVEL).count();
        self.send(all, all.len().saturating_sub(quiet_end + JOIN_OVERLAP))
    }

    pub(super) fn finish(&mut self, all: &[f32]) -> Result<()> {
        self.send(all, all.len())
    }

    fn send(&mut self, all: &[f32], end: usize) -> Result<()> {
        let Some(sink) = self.sink.as_mut() else {
            return Ok(());
        };
        if end <= self.sent {
            return Ok(());
        }
        // Each part is its own small WAV; the level is clamped, not normalised (the whole text's
        // peak is not known yet)
        let part: Vec<f32> = all[self.sent..end].iter().map(|v| v.clamp(-0.95, 0.95)).collect();
        let wav = super::vocoder::NativeVocoder::new(self.sample_rate, 1920, 480, 80).encode_wav_bytes(&part)?;
        use base64::Engine;
        let uri = format!("data:audio/wav;base64,{}", base64::engine::general_purpose::STANDARD.encode(&wav));
        if !sink(uri) {
            return Err(SpeechStopped.into());
        }
        self.sent = end;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Speaks `phrases` of 1000 samples; the listener leaves at part `leaves`
    fn speak(phrases: usize, leaves: usize) -> (usize, usize, Result<()>) {
        let (mut parts, mut made, mut all) = (0, 0, Vec::new());
        let mut sink = |_: String| {
            parts += 1;
            parts < leaves
        };
        let mut stream = AudioStream::new(Some(&mut sink), 24000);
        let mut run = || {
            for _ in 0..phrases {
                made += 1;
                all.extend([0.5f32; 1000]);
                stream.settled(&all)?;
            }
            stream.finish(&all)
        };
        let ended = run();
        (made, parts, ended)
    }

    #[test]
    fn test_speech_ends_at_the_part_nobody_takes() {
        let (made, parts, ended) = speak(20, 2);
        assert_eq!((made, parts), (2, 2), "later phrases are not synthesized");
        // Through a context, as the owner of the model sees it
        assert!(SpeechStopped::caused(&ended.unwrap_err().context("Kokoro")));
        assert!(!SpeechStopped::caused(&anyhow::anyhow!("Speech request cancelled")));
    }

    #[test]
    fn test_every_phrase_is_handed_on_while_someone_listens() {
        let (made, parts, ended) = speak(20, usize::MAX);
        assert_eq!((made, parts), (20, 21), "one part per phrase and the held back end");
        ended.unwrap();
    }
}
