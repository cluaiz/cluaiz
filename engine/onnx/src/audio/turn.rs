//! Fixed graph contracts only. Model admission and session reuse belong to the host.
use super::{config::AudioConfig, stt::compute_log_mel_spectrogram};
use anyhow::{ensure, Context, Result};
use ort::{session::Session, value::Value};
const RATE: usize = 16000;
const WINDOW: usize = RATE * 8;
const FRAME: usize = 512;
const HISTORY: usize = 64;

/// One state per capture stream. Reset on pause, device change, gap or disconnect.
pub struct SileroState {
    history: [f32; HISTORY],
    state: [f32; 256],
}
impl Default for SileroState {
    fn default() -> Self {
        Self {
            history: [0.; HISTORY],
            state: [0.; 256],
        }
    }
}
impl SileroState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn probability(&mut self, session: &mut Session, frame: &[i16]) -> Result<f32> {
        ensure!(
            frame.len() == FRAME,
            "Expected 32 ms of mono PCM16 at 16 kHz"
        );
        let mut samples = Vec::with_capacity(HISTORY + FRAME);
        samples.extend_from_slice(&self.history);
        samples.extend(frame.iter().map(|&s| f32::from(s) / 32768.0));
        let input = Value::from_array(([1usize, HISTORY + FRAME], samples))?;
        let state = Value::from_array(([2usize, 1, 128], self.state.to_vec()))?;
        let rate = Value::from_array(([] as [usize; 0], vec![RATE as i64]))?;
        let outputs = session.run(ort::inputs!["input"=>input,"state"=>state,"sr"=>rate])?;
        ensure!(
            outputs.len() == 2,
            "Expected speech probability and recurrent state"
        );
        let mut values = outputs.values();
        let output = values.next().context("Missing VAD score")?;
        let (score_shape, score) = output.try_extract_tensor::<f32>()?;
        ensure!(
            matches!(&score_shape[..], [1, 1]),
            "Unexpected VAD score shape"
        );
        let recurrent = values.next().context("Missing VAD state")?;
        let (shape, next) = recurrent.try_extract_tensor::<f32>()?;
        ensure!(
            shape.iter().copied().eq([2, 1, 128])
                && next.len() == 256
                && next.iter().all(|v| v.is_finite()),
            "Invalid VAD recurrent state"
        );
        let probability = validated_score(score)?;
        self.state.copy_from_slice(next);
        for (dest, &sample) in self.history.iter_mut().zip(&frame[FRAME - HISTORY..]) {
            *dest = f32::from(sample) / 32768.;
        }
        Ok(probability)
    }
}
fn validated_score(scores: &[f32]) -> Result<f32> {
    ensure!(
        scores.len() == 1 && (0.0..=1.0).contains(&scores[0]),
        "Invalid probability output"
    );
    Ok(scores[0])
}

/// Match the reference front end: keep the tail, pad on the left, normalize the entire window.
fn normalized_tail(samples: &[i16]) -> Result<Vec<f32>> {
    ensure!(!samples.is_empty(), "Empty turn");
    let tail = &samples[samples.len().saturating_sub(WINDOW)..];
    let mut window = vec![0f32; WINDOW];
    for (dst, &value) in window[WINDOW - tail.len()..].iter_mut().zip(tail) {
        *dst = f32::from(value) / 32768.;
    }
    let mean = window.iter().map(|&x| f64::from(x)).sum::<f64>() / WINDOW as f64;
    let variance = window
        .iter()
        .map(|&x| (f64::from(x) - mean).powi(2))
        .sum::<f64>()
        / WINDOW as f64;
    let scale = (variance + 1e-7).sqrt();
    for v in &mut window {
        *v = ((f64::from(*v) - mean) / scale) as f32;
    }
    Ok(window)
}
/// Smart Turn v3.2 expects normalized Whisper features and already returns sigmoid probabilities.
pub fn turn_probability(session: &mut Session, samples: &[i16], score_output: &str) -> Result<f32> {
    ensure!(
        !score_output.is_empty() && session.outputs().iter().any(|o| o.name() == score_output),
        "Turn score output is absent"
    );
    let window = normalized_tail(samples)?;
    let mut config = AudioConfig::from_model_dir(&None);
    config.max_samples = WINDOW;
    config.max_frames = WINDOW / config.hop_length;
    let (mel, frames) = compute_log_mel_spectrogram(&window, &config);
    ensure!(
        frames == 800 && config.n_mels == 80 && mel.len() == 64000,
        "Unexpected turn features"
    );
    let input = Value::from_array(([1usize, config.n_mels, frames], mel))?;
    let outputs = session.run(ort::inputs!["input_features"=>input])?;
    let output = outputs.get(score_output).context("Missing turn score")?;
    let (shape, score) = output.try_extract_tensor::<f32>()?;
    ensure!(
        matches!(&shape[..], [1] | [1, 1]),
        "Unexpected turn score shape"
    );
    validated_score(score)
}
#[cfg(test)]
#[path = "turn_tests.rs"]
mod tests;
