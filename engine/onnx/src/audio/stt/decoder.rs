use super::families::{self, SttEncoderKind};
use crate::engine::OnnxEngine;
use anyhow::{anyhow, Result};
use cluaiz_media::{
    audio::decode_audio,
    resample::{prepare_mono, resample_linear, PeakNormalization},
    source::read_local_or_inline,
};
use ort::value::Value;
use std::collections::HashMap;

impl OnnxEngine {
    pub fn execute_audio_graph(&self, prompt: &str) -> Result<String> {
        self.execute_audio_graph_streaming(prompt, None)
    }

    pub fn execute_audio_graph_streaming(
        &self,
        prompt: &str,
        callback: Option<&mut (dyn FnMut(String) -> bool + Send)>,
    ) -> Result<String> {
        let is_tts = prompt.contains("[TEXT_INPUT]")
            || (!prompt.contains("[AUDIO_INPUT") && !prompt.contains("encoder_hidden_states"));
        if is_tts {
            let session_arc = self
                .acquire_session()
                .map_err(|e| anyhow!("Failed to acquire audio TTS session: {}", e))?;
            let mut session_guard = session_arc
                .lock()
                .map_err(|_| anyhow!("Failed to lock ONNX audio TTS session mutex"))?;
            super::super::tts::route_tts_inference(
                self,
                &mut session_guard,
                prompt,
                self.tokenizer.as_deref(),
            )
        } else {
            self.execute_stt_graph_streaming(prompt, callback)
        }
    }

    pub fn execute_stt_graph(&self, prompt: &str) -> Result<String> {
        self.execute_stt_graph_streaming(prompt, None)
    }

    pub fn execute_stt_graph_streaming(
        &self,
        prompt: &str,
        callback: Option<&mut (dyn FnMut(String) -> bool + Send)>,
    ) -> Result<String> {
        let audio_path = extract_audio_path(prompt)
            .ok_or_else(|| anyhow!("No [AUDIO_INPUT: ...] tag found in prompt"))?;
        let limits = cluaiz_core::Settings::current().media.limits;
        let bytes = read_local_or_inline(&audio_path, limits, |_| Ok(()))?;
        let audio = decode_audio(bytes, limits)?;
        let options = crate::media::SttOptions {
            language: extract_parameter(prompt, "LANGUAGE"),
            languages: extract_parameter(prompt, "LANGUAGES")
                .map(|list| list.split(',').map(|code| code.trim().to_owned()).collect())
                .unwrap_or_default(),
            translate: extract_parameter(prompt, "TRANSLATE_TO")
                .is_some_and(|value| !value.is_empty() && value != "false"),
            ..Default::default()
        };
        self.execute_stt_prepared(&audio, &options, limits, callback)
    }

    /// Consume shared PCM directly; HTTP/file decoding belongs to the caller.
    ///
    /// Audio longer than the model's window (Whisper: 30 s) is split at its quietest moment near
    /// each window's end and the windows are transcribed in order, as whisper.cpp and OpenAI do.
    /// Without an explicit `language`, each window's language is identified on its own (among the
    /// speaker's `languages` when given), so a recording that changes language is followed.
    pub fn execute_stt_prepared(
        &self,
        audio: &cluaiz_core::media::DecodedAudio,
        options: &crate::media::SttOptions,
        limits: cluaiz_core::media_limits::MediaLimits,
        mut callback: Option<&mut (dyn FnMut(String) -> bool + Send)>,
    ) -> Result<String> {
        let pass = options.pass.clone().unwrap_or_default();
        let drafts = pass.growing.as_ref().map(|g| g.texts());
        let mut drafts = drafts.unwrap_or_default().into_iter();
        let mut written: Vec<Vec<u32>> = Vec::new();
        let mut sure = Sure::default();
        let session_arc = self
            .acquire_session()
            .map_err(|e| anyhow!("Failed to acquire audio session: {}", e))?;

        let mut decoder = session_arc
            .lock()
            .map_err(|_| anyhow!("Failed to lock ONNX audio decoder session mutex"))?;
        if !crate::media::is_uncached_decoder(&decoder) {
            return Err(anyhow!("STT requires a validated uncached decoder; unsupported cache inputs are not synthesized"));
        }
        // The decoder that continues from cached keys/values (one token per step), when the
        // package has one; without it every step re-reads the whole transcript so far
        let cached_arc = self.cached_decoder_session.clone();
        let mut cached = match &cached_arc {
            Some(arc) => Some(
                arc.lock()
                    .map_err(|_| anyhow!("Failed to lock ONNX cached decoder session mutex"))?,
            ),
            None => None,
        };

        let t_start = std::time::Instant::now();

        let req_lang = options.language.as_deref().unwrap_or("auto");
        let encoder_arc = self
            .encoder_session
            .as_ref()
            .ok_or_else(|| anyhow!("STT encoder missing"))?;
        let mut encoder = encoder_arc
            .lock()
            .map_err(|_| anyhow!("STT encoder mutex poisoned"))?;
        let encoder_input = families::encoder_input_name(&encoder)
            .ok_or_else(|| anyhow!("Unsupported STT encoder input signature"))?
            .to_owned();
        let profile = families::resolve_stt_profile(self, &encoder_input)?;
        profile.validate_requested_language(req_lang)?;

        let t_pcm = std::time::Instant::now();
        let mono = prepare_mono(audio, PeakNormalization::LimitToUnit, limits)?;
        let pcm = resample_linear(&mono, profile.sample_rate, limits)?;
        drop(mono);
        let pcm_samples = pcm.samples();
        let windows = families::split_windows(pcm_samples, profile.sample_rate, profile.max_samples);
        tracing::debug!(
            "⏱️ [BENCHMARK STT] Step A - PCM Load Time: {:?} (Audio Duration: {:.2}s, Samples: {}, Windows: {})",
            t_pcm.elapsed(),
            pcm_samples.len() as f32 / profile.sample_rate as f32,
            pcm_samples.len(),
            windows.len()
        );

        let tokenizer = self
            .tokenizer
            .as_deref()
            .ok_or_else(|| anyhow!("STT tokenizer missing"))?;
        let mut texts: Vec<String> = Vec::new();
        for window in windows {
            let samples = &pcm_samples[window];
            let t_enc = std::time::Instant::now();
            let hidden_states = match profile.encoder_kind {
                SttEncoderKind::MelSpectrogram { .. } => {
                    families::whisper::encode_whisper_features(&mut encoder, samples, &profile, limits, &pass)?
                }
                SttEncoderKind::RawWaveform { .. } => {
                    families::moonshine::encode_moonshine_waveform(&mut encoder, samples, &profile, limits, &pass)?
                }
            };
            tracing::debug!(
                "⏱️ [BENCHMARK STT] Step C - Encoder ONNX Model Inference Time: {:?}",
                t_enc.elapsed()
            );
            let encoder_val: Value = Value::from_array(hidden_states)
                .map(|v| v.into())
                .map_err(|e| anyhow!("Failed to construct encoder hidden states tensor: {}", e))?;

            let prompt = self.decoder_prompt(&mut decoder, &encoder_val, &profile, options)?;
            let window_secs = samples.len() as f32 / profile.sample_rate as f32;
            // Later windows continue the text after a space
            let separator = if texts.is_empty() { "" } else { " " };
            let decoded = decode_window(
                &mut decoder,
                cached.as_deref_mut(),
                &encoder_val,
                prompt,
                &drafts.next().unwrap_or_default(),
                &profile,
                profile.max_decode_steps(window_secs),
                tokenizer,
                separator,
                &mut callback,
                &pass,
            )?;
            let read = |tokens: &[u32]| {
                let text = tokenizer.decode(&words(tokens, &profile), true).map_err(|e| anyhow!(e.to_string()))?;
                Ok::<_, anyhow::Error>(text.trim().to_string())
            };
            let text = read(&decoded.tokens)?;
            if pass.growing.is_some() {
                let certain = read(&decoded.tokens[..decoded.sure])?;
                sure.window(&text, certain.trim_end_matches('\u{FFFD}'));
                written.push(decoded.tokens);
            }
            if !text.is_empty() {
                texts.push(text);
            }
        }
        if let Some(growing) = &pass.growing {
            growing.keep(written, sure.bytes);
        }

        tracing::debug!(
            "⏱️ [BENCHMARK STT] Total STT Execution Time: {:?}",
            t_start.elapsed()
        );
        // No words in it: an empty text, which is a result and no failure
        Ok(texts.join(" "))
    }

    /// The decoder's starting tokens for one window: start of transcript, then (Whisper) the
    /// language, the task and "no timestamps". The language is the requested one, else the one the
    /// decoder rates most likely for this window among the speaker's languages (or all it knows).
    fn decoder_prompt(
        &self,
        decoder: &mut ort::session::Session,
        encoder_val: &Value,
        profile: &families::SttFamilyProfile,
        options: &crate::media::SttOptions,
    ) -> Result<Vec<i64>> {
        let mut prompt: Vec<i64> = vec![profile.decoder_start_token];
        let (Some(transcribe), Some(translate), Some(no_timestamps)) = (
            profile.transcribe_token,
            profile.translate_token,
            profile.no_timestamps_token,
        ) else {
            if options.translate {
                return Err(anyhow!("Speech translation is not supported by this STT model"));
            }
            return Ok(prompt);
        };
        let tokenizer = self
            .tokenizer
            .as_deref()
            .ok_or_else(|| anyhow!("STT tokenizer missing"))?;
        let vocab = tokenizer.get_vocab(true);
        let clean_lang = options
            .language
            .as_deref()
            .unwrap_or("auto")
            .trim()
            .to_lowercase();

        let mut chosen: Option<i64> = None;
        // 1. Explicit language
        if !clean_lang.is_empty() && clean_lang != "auto" {
            chosen = [
                format!("<|{clean_lang}|>"),
                clean_lang.clone(),
                format!("<|code_{clean_lang}|>"),
            ]
            .iter()
            .find_map(|token| vocab.get(token).map(|&id| id as i64));
            if chosen.is_none() {
                return Err(anyhow!("Requested language is not present in the STT tokenizer"));
            }
        }

        // 2. The speaker's languages this model knows (unknown ones are skipped; none known: all)
        if chosen.is_none() {
            let wanted: Vec<String> = options
                .languages
                .iter()
                .map(|code| families::base_language(code))
                .filter(|code| !code.is_empty())
                .collect();
            let mut all_lang_ids: Vec<i64> = Vec::new();
            let mut lang_token_ids: Vec<i64> = Vec::new();
            for (tok_str, &tok_id) in vocab.iter() {
                if let Some(code) = families::language_of_token(tok_str) {
                    all_lang_ids.push(tok_id as i64);
                    if wanted.iter().any(|w| w == code) {
                        lang_token_ids.push(tok_id as i64);
                    }
                }
            }
            if lang_token_ids.is_empty() {
                if !wanted.is_empty() {
                    tracing::debug!("STT model knows none of the speaker's languages; detecting among all");
                }
                lang_token_ids = all_lang_ids;
            }
            chosen = if lang_token_ids.len() == 1 {
                // One language left: it is the language, no detection needed
                lang_token_ids.first().copied()
            } else {
                detect_language(decoder, encoder_val, profile.decoder_start_token, &lang_token_ids, tokenizer)
            };
        }

        if let Some(lang_id) = chosen {
            prompt.push(lang_id);
        }
        prompt.push(if options.translate { translate } else { transcribe });
        prompt.push(no_timestamps);
        Ok(prompt)
    }
}

/// The language token the decoder rates highest right after "start of transcript" (Whisper's
/// language identification), among `candidates`.
fn detect_language(
    decoder: &mut ort::session::Session,
    encoder_val: &Value,
    start_token: i64,
    candidates: &[i64],
    tokenizer: &tokenizers::Tokenizer,
) -> Option<i64> {
    let ids: Value = Value::from_array(([1usize, 1usize], vec![start_token])).ok()?.into();
    let outputs = decoder.run(decoder_inputs(decoder, &ids, encoder_val)).ok()?;
    let (shape, data) = outputs.get("logits")?.try_extract_tensor::<f32>().ok()?;
    let logits = last_position(&shape.iter().map(|&s| s as usize).collect::<Vec<_>>(), data)?;
    let best = candidates
        .iter()
        .copied()
        .filter(|&id| (id as usize) < logits.len())
        .max_by(|&a, &b| logits[a as usize].total_cmp(&logits[b as usize]))?;
    if let Ok(name) = tokenizer.decode(&[best as u32], false) {
        tracing::debug!("🌍 [STT Dynamic Probing] Auto-Detected Language Token: '{}' (ID: {})", name.trim(), best);
    }
    Some(best)
}

/// Inputs of the uncached decoder: the token ids and the encoder's hidden states.
fn decoder_inputs<'v>(
    decoder: &ort::session::Session,
    ids: &'v Value,
    encoder_val: &'v Value,
) -> HashMap<String, &'v Value> {
    decoder
        .inputs()
        .iter()
        .filter_map(|input| {
            let name = input.name();
            if name.contains("input_ids") {
                Some((name.to_owned(), ids))
            } else if name.contains("encoder_hidden_states") {
                Some((name.to_owned(), encoder_val))
            } else {
                None
            }
        })
        .collect()
}

/// The logits of the last position of a `[batch, sequence, vocab]` (or `[sequence, vocab]`) tensor.
fn last_position<'d>(shape: &[usize], data: &'d [f32]) -> Option<&'d [f32]> {
    let vocab = *shape.last()?;
    let rows = match shape.len() {
        0 | 1 => 1,
        2 => shape[0],
        _ => shape[shape.len() - 2],
    };
    let offset = rows.checked_sub(1)?.checked_mul(vocab)?;
    data.get(offset..offset.checked_add(vocab)?)
}

/// The tokens without the time marks
fn words(tokens: &[u32], profile: &families::SttFamilyProfile) -> Vec<u32> {
    tokens.iter().copied().filter(|&t| !profile.is_mark(t)).collect()
}

/// Whether the model writes time marks, by its scores for what follows the task: the marks together
/// against "no timestamps". A model trained only on text with marks gives wrong words without them.
fn wants_marks(logits: &[f32], profile: &families::SttFamilyProfile) -> bool {
    let Some(none) = profile.no_timestamps_token.and_then(|t| usize::try_from(t).ok()) else {
        return false;
    };
    let (Some(&none), Some(marks)) = (logits.get(none), logits.get(none + 1..)) else {
        return false;
    };
    marks.iter().map(|&l| (l - none).exp()).sum::<f32>() > MARKS_OVER_NONE
}
/// A model that knows both ways stays with "no timestamps", which takes fewer steps
const MARKS_OVER_NONE: f32 = 100.0;

/// Which tokens may follow `said` in a text with time marks: each part of the text stands between two
/// marks, the first mark is in the first second, and no mark lies before an earlier one.
fn fits_marks(tok: i64, said: &[u32], profile: &families::SttFamilyProfile) -> bool {
    const FIRST_SECOND: i64 = 50;
    let mark = |t: &u32| profile.is_mark(*t);
    let Some(last) = said.last() else {
        return u32::try_from(tok).is_ok_and(|t| profile.is_mark(t))
            && profile.no_timestamps_token.is_some_and(|none| tok <= none + 1 + FIRST_SECOND);
    };
    let opened = mark(last) && said.iter().rev().nth(1).is_none_or(mark);
    if !u32::try_from(tok).is_ok_and(|t| profile.is_mark(t)) {
        return !mark(last) || opened || tok == profile.eos_token;
    }
    let latest = said.iter().rev().find(|t| mark(t)).map_or(0, |&t| i64::from(t));
    !opened && (tok > latest || mark(last) && tok == latest)
}

/// Greedy choice of the next token: the highest score among the tokens a transcript may hold.
/// With `marks`, a time mark is chosen when all marks together are likelier than the best word.
///
/// Scores of tokens already said are not lowered. Whisper spells most scripts with a few byte tokens
/// that come again in nearly every letter, so a repetition penalty drives the text out of its script
/// and makes words wrong; a decoder that got stuck is stopped by `repeated_tail`.
fn next_token(logits: &[f32], profile: &families::SttFamilyProfile, said: &[u32], marks: bool) -> Result<u32> {
    let mut best: [Option<(u32, f32)>; 2] = [None; 2];
    let allowed = |tok: i64, mark: bool| {
        let after_text = profile.no_timestamps_token.is_some_and(|none| tok == none || mark && !marks);
        tok != profile.decoder_start_token
            && !after_text
            && !profile.never.contains(&tok)
            && !(said.is_empty() && profile.never_first.contains(&tok))
            && (!marks || fits_marks(tok, said, profile))
    };
    for (tok, &score) in (0u32..).zip(logits) {
        let mark = profile.is_mark(tok);
        let best = &mut best[usize::from(mark)];
        if best.is_none_or(|(_, b)| score > b) && allowed(i64::from(tok), mark) {
            *best = Some((tok, score));
        }
    }
    let [word, mark] = best.map(|b| b.filter(|(_, score)| score.is_finite()));
    let all_marks = |over: f32| -> f32 {
        let open = (0u32..).zip(logits).filter(|&(t, _)| profile.is_mark(t) && allowed(i64::from(t), true));
        open.map(|(_, &l)| (l - over).exp()).sum()
    };
    match (word, mark) {
        (Some((_, over)), Some((mark, _))) if all_marks(over) > 1.0 => Ok(mark),
        (Some((tok, _)), _) | (None, Some((tok, _))) => Ok(tok),
        _ => Err(anyhow!("STT logits contain no finite selectable score")),
    }
}

/// How many tokens at the end only repeat the ones before them. A decoder that is stuck writes the
/// same tokens until its limit; nobody says one phrase four times and 16 tokens long without a change.
fn repeated_tail(tokens: &[u32]) -> usize {
    const LONGEST: usize = 40;
    const TIMES: usize = 4;
    const TOKENS: usize = 16;
    for period in 1..=LONGEST {
        let times = TIMES.max(TOKENS.div_ceil(period));
        let Some(start) = tokens.len().checked_sub(period * times) else {
            continue;
        };
        let tail = &tokens[start..];
        if tail[period..].iter().zip(tail).all(|(a, b)| a == b) {
            return period * (times - 1);
        }
    }
    0
}

/// A token the model gives less than this is not shown while the user talks
const SURE: f32 = 0.5;

/// Up to where the text of all windows is sure, in bytes
#[derive(Default)]
struct Sure {
    bytes: usize,
    all: usize,
    ended: bool,
}
impl Sure {
    fn window(&mut self, text: &str, certain: &str) {
        if text.is_empty() {
            return;
        }
        let gap = usize::from(self.all > 0);
        if !self.ended {
            self.bytes = self.all + gap + certain.len();
            self.ended = certain.len() < text.len();
        }
        self.all += gap + text.len();
    }
}

/// How likely the model holds a token of this score
fn probability(logits: &[f32], score: f32) -> f32 {
    let all: f32 = logits.iter().map(|&l| (l - score).exp()).filter(|v| v.is_finite()).sum();
    1.0 / all.max(1.0)
}

/// The text of one window
struct Decoded {
    tokens: Vec<u32>,
    /// How many of them come before the first one the model was not sure of
    sure: usize,
}

/// Keys/values by the cached decoder's input name (`past_key_values.<layer>.<kind>.<key|value>`)
type Cache = HashMap<String, Value>;

/// The scores of a step for each position it read
struct Scores {
    vocab: usize,
    data: Vec<f32>,
}
impl Scores {
    /// The scores `back` positions before the last one
    fn at(&self, back: usize) -> Result<&[f32]> {
        let end = self.data.len().checked_sub(back * self.vocab);
        end.and_then(|end| self.data.get(end.checked_sub(self.vocab)?..end))
            .ok_or_else(|| anyhow!("STT logits tensor shape is out of bounds"))
    }
}

/// One run of a decoder. The keys/values it returns replace those in `cache`
fn step(
    decoder: &mut ort::session::Session,
    inputs: HashMap<String, &Value>,
) -> Result<(Scores, Cache)> {
    let outputs = decoder.run(inputs)?;
    let (mut scores, mut cache) = (None, Cache::new());
    for (name, value) in outputs {
        if name == "logits" {
            let (shape, data) = value.try_extract_tensor::<f32>()?;
            let vocab = shape.last().and_then(|&v| usize::try_from(v).ok()).filter(|&v| v > 0);
            scores = vocab.map(|vocab| Scores { vocab, data: data.to_vec() });
        } else if let Some(rest) = name.strip_prefix("present.") {
            cache.insert(format!("past_key_values.{rest}"), value);
        }
    }
    Ok((scores.ok_or_else(|| anyhow!("STT decoder returned no usable logits"))?, cache))
}

/// Takes the last `back` positions out of what the decoder remembers of its own text. `None`: this
/// cache cannot be cut, and the text must be read again
fn forget(cache: Cache, back: usize) -> Option<Cache> {
    if back == 0 {
        return Some(cache);
    }
    let cut = |(name, value): (String, Value)| {
        if !name.contains(".decoder.") {
            return Some((name, value));
        }
        let (shape, data) = value.try_extract_tensor::<f32>().ok()?;
        let shape: Vec<usize> = shape.iter().map(|&n| n as usize).collect();
        let &[batch, heads, length, width] = &shape[..] else { return None };
        let kept = length.checked_sub(back)?;
        let rows = data.chunks_exact((length * width).max(1));
        let short: Vec<f32> = rows.flat_map(|row| &row[..kept * width]).copied().collect();
        let short = Value::from_array(([batch, heads, kept, width], short)).ok()?;
        Some((name, short.into()))
    };
    cache.into_iter().map(cut).collect()
}

/// Decodes one window's transcript tokens (after `prompt`) until end of text.
///
/// With `cached` (a decoder taking `past_key_values.*`), the first step runs the full decoder,
/// which also returns every layer's keys/values (`present.*`); each later step feeds only the new
/// token plus those keys/values, so a step costs the same however long the transcript is. Without
/// it, every step re-reads the whole sequence. New text reaches `callback` as it is decoded.
///
/// `draft` is what this window said when the recording was shorter. The first step reads it too and
/// scores all its tokens at once; those the model would choose now are taken without a step of their own.
#[allow(clippy::too_many_arguments)]
fn decode_window(
    decoder: &mut ort::session::Session,
    mut cached: Option<&mut ort::session::Session>,
    encoder_val: &Value,
    prompt: Vec<i64>,
    draft: &[u32],
    profile: &families::SttFamilyProfile,
    max_steps: usize,
    tokenizer: &tokenizers::Tokenizer,
    separator: &str,
    callback: &mut Option<&mut (dyn FnMut(String) -> bool + Send)>,
    pass: &crate::media::SttPass,
) -> Result<Decoded> {
    let measured = pass.growing.is_some();
    let choose = |logits: &[f32], said: &[u32], marks: bool| -> Result<(u32, bool)> {
        let next = next_token(logits, profile, said, marks)?;
        // A doubt about the time is no doubt about the words
        let sure = !measured || profile.is_mark(next) || probability(logits, logits[next as usize]) >= SURE;
        Ok((next, sure))
    };
    let mut ids = prompt;
    let mut cache = Cache::new();
    let mut known: std::collections::VecDeque<(u32, bool)> = Default::default();
    // The first step reads the prompt with "no timestamps" at its end, and its scores before that token
    // tell whether the model would have written it. If not, the step is made again without it
    let plain = profile.no_timestamps_token.is_some_and(|none| ids.last() == Some(&none));
    let mut marks = draft.first().is_some_and(|&t| profile.is_mark(t));
    if plain && marks {
        ids.pop();
    }
    if !draft.is_empty() && draft.len() < max_steps {
        pass.check()?;
        let all: Vec<i64> = ids.iter().copied().chain(draft.iter().map(|&t| t as i64)).collect();
        let seq: Value = Value::from_array(([1usize, all.len()], all))?.into();
        let (scores, made) = step(decoder, decoder_inputs(decoder, &seq, encoder_val))?;
        let mut same = 0;
        loop {
            let (next, sure) = choose(scores.at(draft.len() - same)?, &draft[..same], marks)?;
            known.push_back((next, sure));
            if draft.get(same) != Some(&next) {
                break;
            }
            same += 1;
        }
        if cached.is_some() {
            cache = forget(made, draft.len() - same).unwrap_or_default();
        }
    }
    let mut speech_tokens: Vec<u32> = Vec::new();
    let mut sure_tokens = None;
    let mut emitted_bytes = 0usize;
    let mut ended = false;

    for number in 0..max_steps {
        pass.check()?;
        let (next, sure) = if let Some(known) = known.pop_front() {
            known
        } else if let (false, Some(cached_decoder)) = (cache.is_empty(), cached.as_deref_mut()) {
            let last = *ids.last().ok_or_else(|| anyhow!("STT decoder has no token to continue from"))?;
            let new_id: Value = Value::from_array(([1usize, 1usize], vec![last]))?.into();
            let mut inputs: HashMap<String, &Value> = HashMap::new();
            for input in cached_decoder.inputs() {
                let name = input.name();
                if name.contains("input_ids") {
                    inputs.insert(name.to_owned(), &new_id);
                } else if let Some(value) = cache.get(name) {
                    inputs.insert(name.to_owned(), value);
                } else {
                    return Err(anyhow!("STT cached decoder input {name} has no cached value"));
                }
            }
            let (scores, updates) = step(cached_decoder, inputs)?;
            cache.extend(updates);
            choose(scores.at(0)?, &speech_tokens, marks)?
        } else {
            let seq: Value = Value::from_array(([1usize, ids.len()], ids.clone()))?.into();
            let (mut scores, mut made) = step(decoder, decoder_inputs(decoder, &seq, encoder_val))?;
            if number == 0 && plain && !marks && wants_marks(scores.at(1)?, profile) {
                marks = true;
                ids.pop();
                let seq: Value = Value::from_array(([1usize, ids.len()], ids.clone()))?.into();
                (scores, made) = step(decoder, decoder_inputs(decoder, &seq, encoder_val))?;
            }
            if cached.is_some() {
                cache = made;
            }
            choose(scores.at(0)?, &speech_tokens, marks)?
        };
        if next == profile.eos_token as u32 {
            ended = true;
            break;
        }
        if !sure && sure_tokens.is_none() {
            sure_tokens = Some(speech_tokens.len());
        }
        speech_tokens.push(next);
        ids.push(next as i64);
        // Marks between the repeated words are different each time
        let repeated = if profile.is_mark(next) { 0 } else { repeated_tail(&words(&speech_tokens, profile)) };
        if repeated > 0 {
            tracing::debug!("STT decoder repeats itself; {repeated} tokens dropped");
            let last = speech_tokens.iter().enumerate().rev().filter(|(_, &t)| !profile.is_mark(t)).nth(repeated - 1);
            speech_tokens.truncate(last.map_or(0, |(at, _)| at));
            ended = true;
            break;
        }

        if let Some(cb) = callback.as_mut() {
            if let Ok(full_text) = tokenizer.decode(&words(&speech_tokens, profile), false) {
                // Multi-byte guard: wait while the text ends in an incomplete character
                if !full_text.ends_with('\u{FFFD}') && full_text.len() > emitted_bytes {
                    let delta = &full_text[emitted_bytes..];
                    let delta = if emitted_bytes == 0 {
                        format!("{separator}{}", delta.trim_start())
                    } else {
                        delta.to_string()
                    };
                    if !delta.is_empty() && !cb(delta) {
                        return Err(crate::audio::tts::SpeechStopped.into());
                    }
                    emitted_bytes = full_text.len();
                }
            }
        }
    }
    if !ended {
        return Err(anyhow!("STT decoder token budget exhausted before end of transcript"));
    }
    let sure = sure_tokens.unwrap_or(usize::MAX).min(speech_tokens.len());
    Ok(Decoded { tokens: speech_tokens, sure })
}

fn extract_audio_path(prompt: &str) -> Option<String> {
    let tag = "[AUDIO_INPUT:";
    let start = prompt.find(tag)?;
    let rest = &prompt[start + tag.len()..];
    let end = rest.find(']')?;
    Some(rest[..end].trim().to_string())
}

fn extract_parameter(prompt: &str, param_name: &str) -> Option<String> {
    let tag = format!("[{}:", param_name);
    let start = prompt.find(&tag)?;
    let rest = &prompt[start + tag.len()..];
    let end = rest.find(']')?;
    Some(rest[..end].trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> families::SttFamilyProfile {
        families::SttFamilyProfile {
            sample_rate: 16000,
            max_samples: 480_000,
            encoder_kind: SttEncoderKind::RawWaveform { do_normalize: false },
            max_target_positions: 448,
            decoder_start_token: 5,
            eos_token: 4,
            transcribe_token: Some(6),
            translate_token: Some(7),
            no_timestamps_token: Some(8),
            never: vec![2],
            never_first: vec![1],
            supported_languages: Vec::new(),
            tokens_per_second_budget: 0.0,
            min_token_budget: 448,
        }
    }

    #[test]
    fn a_token_that_was_said_keeps_its_score() {
        // 3 is the best in every step, however often it was said
        let logits = [0.0, 0.5, 9.0, 1.0, 0.9, 9.0, 0.0, 0.0, 9.0, 9.0];
        for _ in 0..3 {
            assert_eq!(next_token(&logits, &profile(), &[0], false).unwrap(), 3);
        }
    }

    #[test]
    fn tokens_that_are_no_text_are_never_chosen() {
        // 2 is refused by the model's own list, 5 starts a transcript, 8 and 9 are time marks
        let logits = [0.0, 3.0, 9.0, 1.0, 0.9, 9.0, 0.0, 0.0, 9.0, 9.0];
        assert_eq!(next_token(&logits, &profile(), &[0], false).unwrap(), 1);
        assert_eq!(next_token(&logits, &profile(), &[], false).unwrap(), 3, "1 cannot come first");
        assert!(next_token(&[f32::NAN; 4], &profile(), &[0], false).is_err());
    }

    /// 0, 1 and 3 are words, 4 ends the text, 9 to 11 are time marks
    #[test]
    fn words_stand_between_two_time_marks() {
        let p = profile();
        let next = |scores: [f32; 12], said: &[u32]| next_token(&scores, &p, said, true).unwrap();
        let word = [0.0, 0.0, 0.0, 9.0, 1.0, 0.0, 0.0, 0.0, 0.0, 2.0, 3.0, 1.0];
        assert_eq!(next(word, &[]), 10, "a mark begins the text");
        assert_eq!(next(word, &[9]), 3, "then come words");
        assert_eq!(next(word, &[9, 3]), 3);
        assert_eq!(next(word, &[9, 3, 10]), 10, "no word follows the closing mark, and no earlier mark");
        assert_eq!(next(word, &[9, 3, 10, 10]), 3);
        let mut marks = [0.0, 0.0, 0.0, 2.0, 1.0, 0.0, 0.0, 0.0, 9.0, 1.5, 1.6, 1.5];
        assert_eq!(next(marks, &[9, 3]), 10, "together the marks are likelier than the best word");
        assert_eq!(next_token(&marks, &p, &[3], false).unwrap(), 3, "without marks none is chosen");
        marks[4] = 8.0;
        assert_eq!(next(marks, &[9, 3, 10]), 4);
        assert_eq!(words(&[9, 3, 1, 10], &p), [3, 1]);
    }

    #[test]
    fn a_model_shows_whether_it_writes_time_marks() {
        let mut scores = [0.0f32; 12];
        assert!(!wants_marks(&scores, &profile()), "a model that knows both ways");
        scores[9] = 12.0;
        assert!(wants_marks(&scores, &profile()));
        scores[8] = 14.0;
        assert!(!wants_marks(&scores, &profile()));
        assert!(!wants_marks(&scores[..4], &profile()));
    }

    #[test]
    fn a_cache_is_cut_at_its_end_for_every_head() {
        // 2 heads, 3 positions, 2 values each
        let own: Value = Value::from_array(([1usize, 2, 3, 2], (0..12).map(|v| v as f32).collect::<Vec<_>>())).unwrap().into();
        let sound: Value = Value::from_array(([1usize, 1, 4, 1], vec![1.0f32; 4])).unwrap().into();
        let cache = Cache::from([("past_key_values.0.decoder.key".into(), own), ("past_key_values.0.encoder.key".into(), sound)]);
        let cut = forget(cache, 1).unwrap();
        let (shape, data) = cut["past_key_values.0.decoder.key"].try_extract_tensor::<f32>().unwrap();
        assert_eq!((&shape[..], data), (&[1, 2, 2, 2][..], &[0.0, 1.0, 2.0, 3.0, 6.0, 7.0, 8.0, 9.0][..]));
        let (shape, _) = cut["past_key_values.0.encoder.key"].try_extract_tensor::<f32>().unwrap();
        assert_eq!(&shape[..], &[1, 1, 4, 1], "what the encoder heard stays");
        assert!(forget(cut, 3).is_none());
    }

    #[test]
    fn the_sure_text_ends_at_the_first_doubt_of_any_window() {
        let mut s = Sure::default();
        s.window("one two", "one two");
        s.window("three four", "three");
        s.window("five", "five");
        assert_eq!(s.bytes, "one two three".len());
        assert!((probability(&[1.0, 1.0, f32::NEG_INFINITY], 1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn only_a_decoder_that_is_stuck_is_stopped() {
        assert_eq!(repeated_tail(&[7; 15]), 0);
        assert_eq!(repeated_tail(&[7; 16]), 15);
        let phrase = [1, 2, 3, 4, 5, 6];
        assert_eq!(repeated_tail(&phrase.repeat(3)), 0, "said three times");
        assert_eq!(repeated_tail(&phrase.repeat(4)), 18);
        // Letters of one script share their first byte tokens
        let letters: Vec<u32> = (0..60).map(|i| if i % 2 == 0 { 9 } else { i }).collect();
        assert_eq!(repeated_tail(&letters), 0);
    }
}
