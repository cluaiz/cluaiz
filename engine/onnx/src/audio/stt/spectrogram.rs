use super::super::config::AudioConfig;
use super::mel_bank::build_mel_filterbank;
use std::f32::consts::PI;
use rayon::prelude::*;

/// The least energy a band counts with
const SILENCE: f32 = 1e-10;

pub fn compute_log_mel_spectrogram(samples: &[f32], config: &AudioConfig) -> (Vec<f32>, usize) {
    let actual_samples = samples.len().min(config.max_samples);
    let target_len = config.max_samples;
    let pad_len = config.n_fft / 2;
    // Every frame whose window still touches the recording; the later ones are silence
    let actual_frames = ((actual_samples + pad_len).div_ceil(config.hop_length) + 1).min(config.max_frames);

    let mut s30 = vec![0.0f32; target_len];
    let copy_len = samples.len().min(target_len);
    s30[..copy_len].copy_from_slice(&samples[..copy_len]);

    let total_len = target_len + 2 * pad_len;
    let mut padded = vec![0.0f32; total_len];
    padded[pad_len..pad_len + target_len].copy_from_slice(&s30);

    for i in 0..pad_len {
        padded[pad_len - 1 - i] = s30.get(i + 1).copied().unwrap_or(0.0);
    }
    for i in 0..pad_len {
        let idx = target_len.saturating_sub(2 + i);
        padded[pad_len + target_len + i] = s30.get(idx).copied().unwrap_or(0.0);
    }

    let window: Vec<f32> = (0..config.n_fft)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / config.n_fft as f32).cos()))
        .collect();

    let filters = build_mel_filterbank(config);
    let n_bins = config.n_fft / 2 + 1;

    let frame_energies: Vec<Vec<f32>> = (0..actual_frames)
        .into_par_iter()
        .map(|frame_idx| {
            let mut planner = rustfft::FftPlanner::<f32>::new();
            let fft_plan = planner.plan_fft_forward(config.n_fft);

            let start = frame_idx * config.hop_length;
            let mut complex_buf = vec![rustfft::num_complex::Complex::new(0.0f32, 0.0f32); config.n_fft];

            for i in 0..config.n_fft {
                let s = if start + i < padded.len() { padded[start + i] } else { 0.0 };
                let windowed = s * window[i];
                complex_buf[i].re = windowed;
            }

            fft_plan.process(&mut complex_buf);

            let mut mels = vec![0.0f32; config.n_mels];
            for mel_idx in 0..config.n_mels {
                let filter_row = &filters[mel_idx];
                let mut energy = 0.0f32;
                for bin in 0..n_bins {
                    let power = complex_buf[bin].norm_sqr();
                    energy += filter_row[bin] * power;
                }
                mels[mel_idx] = energy.max(SILENCE).log10();
            }
            mels
        })
        .collect();

    let mut mel_matrix = vec![vec![0.0f32; actual_frames]; config.n_mels];
    for (frame_idx, mels) in frame_energies.into_iter().enumerate() {
        for mel_idx in 0..config.n_mels {
            mel_matrix[mel_idx][frame_idx] = mels[mel_idx];
        }
    }

    let global_max = mel_matrix.iter()
        .flat_map(|r| r.iter())
        .cloned()
        .fold(f32::NEG_INFINITY, f32::max);

    let normalized = |v: f32| (v.max(global_max - 8.0) + 4.0) / 4.0;
    // Silence after the recording is normalized like the rest of it: Whisper was trained on that value,
    // which depends on the loudest moment
    let silence_normalized = normalized(SILENCE.log10());

    let mut flat = Vec::with_capacity(config.n_mels * config.max_frames);
    for mel_idx in 0..config.n_mels {
        for frame_idx in 0..config.max_frames {
            if frame_idx < actual_frames {
                let v = mel_matrix[mel_idx][frame_idx];
                flat.push(normalized(v));
            } else {
                flat.push(silence_normalized);
            }
        }
    }
    (flat, actual_frames)
}
