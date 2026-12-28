use super::models::Models;
use crate::{
    cep::CallCtx,
    handlers::audio::{self, AudioExecuteRequest, AudioParameters, Held, InputSource},
    voice::{frames::RATE, session::Turn},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use cluaiz_cep::{Call, CepError};
use cluaiz_core::media_limits::MediaLimits;
use cluaiz_runtime::onnx_host::{AudioEvent, Growing, SttPass, WordTime, WordTimes};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
    Arc,
};
use tokio::sync::mpsc::{unbounded_channel, Receiver, UnboundedReceiver, UnboundedSender};
/// One part of a spoken answer
pub(super) struct Part {
    /// Number of the sentence it belongs to, from 1
    pub sentence: u32,
    pub rate: u32,
    pub pcm: Vec<i16>,
    /// When words of the sentence are heard, for a voice that tells it. Some may sound in the next part
    pub words: Vec<WordTime>,
}
/// Takes the parts of one answer. It never makes the speech worker wait for a client that plays: the
/// worker holds the lock that the recognition of every call needs.
pub(super) struct Speech {
    to: UnboundedSender<Part>,
    rate: AtomicU32,
    samples: AtomicU64,
}
impl Speech {
    pub fn new() -> (Self, UnboundedReceiver<Part>) {
        let (to, parts) = unbounded_channel();
        let (rate, samples) = Default::default();
        (Self { to, rate, samples }, parts)
    }
    /// How much was made until now
    pub fn ms(&self) -> u64 {
        self.samples.load(Relaxed) * 1000 / u64::from(self.rate.load(Relaxed).max(1))
    }
    /// Whether a part was made
    pub fn began(&self) -> bool {
        self.samples.load(Relaxed) > 0
    }
    fn take(&self, sentence: u32, (rate, pcm): (u32, Vec<i16>), words: Vec<WordTime>) -> Result<(), CepError> {
        if self.began() && self.rate.load(Relaxed) != rate {
            return Err(failed());
        }
        self.rate.store(rate, Relaxed);
        self.samples.fetch_add(pcm.len() as u64, Relaxed);
        let part = Part {
            sentence,
            rate,
            pcm,
            words,
        };
        self.to.send(part).map_err(|_| CepError::cancelled())
    }
}
/// How often a turn that waits for a speech model looks whether it was stopped
const CANCEL_CHECK: std::time::Duration = std::time::Duration::from_millis(25);
fn failed() -> CepError {
    CepError::unavailable("voice_media", "Speech worker could not complete the turn")
}
/// The caller gets the plain refusal; the worker's own reason goes to the log
fn worker_failed(reason: String) -> CepError {
    let reason = without_quoted(&reason);
    tracing::warn!("Speech worker of the call failed: {reason}");
    failed()
}
/// The reason without what stands in quotes. There a worker names a symbol of the text it reads aloud
/// ("No TTS spoken form for symbol '+'") or a path in the user's home
fn without_quoted(reason: &str) -> String {
    let (mut out, mut open, mut before) = (String::new(), None, ' ');
    let mut rest = reason.chars();
    while let Some(c) = rest.next() {
        match open {
            // The next one is escaped
            Some(_) if c == '\\' => drop(rest.next()),
            Some(quote) if c == quote => {
                out.push(c);
                open = None;
            }
            Some(_) => {}
            None => {
                out.push(c);
                // Not the apostrophe of "model's"
                if matches!(c, '\'' | '"' | '`') && !before.is_alphanumeric() {
                    out.push('…');
                    open = Some(c);
                }
            }
        }
        before = c;
    }
    out
}
/// Ends a recognition whose result nobody takes
struct Reading {
    pass: Arc<SttPass>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Reading {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
        self.pass.stop();
    }
}
/// What the user said. Dropping it stops the model at once. `growing`: the recording this belongs to,
/// when it is read more than once
pub(super) async fn recognize(
    ctx: &CallCtx,
    call: &Call,
    m: &Models,
    input: InputSource,
    growing: Option<Arc<Growing>>,
) -> Result<String, CepError> {
    let pass = Arc::new(growing.map(SttPass::of).unwrap_or_default());
    let reading = Reading { pass, cancelled: Arc::default() };
    let held = Held { pass: Some(reading.pass.clone()), ..Default::default() };
    let handles = (reading.cancelled.clone(), held);
    let mut events = dispatch(ctx, call, handles, m, input).await?;
    while let Some(event) = events.recv().await {
        if let AudioEvent::Completed(output) = event.map_err(worker_failed)? {
            return audio::audio_output(output).text.ok_or_else(failed);
        }
    }
    Err(failed())
}
/// Loads the recognition model and lets it hear a moment of silence, because the first run of a model
/// takes longer than the next ones
pub(super) async fn warm_recognition(ctx: &CallCtx, call: &Call, m: &Models) {
    if let Ok(silence) = encode(vec![0; RATE / 2]).await {
        let _ = recognize(ctx, call, m, silence, None).await;
    }
}
/// The same for the voice. A digit is read in every language
pub(super) async fn warm_voice(ctx: &CallCtx, call: &Call, m: &Models) {
    let input = InputSource {
        source_type: "text".into(),
        data: "1".into(),
    };
    if let Ok(mut events) = dispatch(ctx, call, (Arc::default(), Held::default()), m, input).await {
        while events.recv().await.is_some() {}
    }
}
/// Makes one sentence and hands each part on when the model sends it
pub(super) async fn speak(
    ctx: &CallCtx,
    call: &Call,
    t: &Turn,
    m: &Models,
    (sentence, text): (u32, String),
    speech: &Speech,
) -> Result<(), CepError> {
    let input = InputSource {
        source_type: "text".into(),
        data: text,
    };
    until_stopped(t, async {
        let words = Arc::<WordTimes>::default();
        let held = Held { words: Some(words.clone()), ..Default::default() };
        let mut events = dispatch(ctx, call, (t.cancellation(), held), m, input).await?;
        let mut parts = false;
        while let Some(event) = events.recv().await {
            match event.map_err(worker_failed)? {
                AudioEvent::Chunk(uri) => {
                    speech.take(sentence, decode(uri).await?, words.take())?;
                    parts = true;
                }
                // The same speech once more, for those who did not take the parts
                AudioEvent::Completed(_) if parts => return Ok(()),
                // This voice sends no parts
                AudioEvent::Completed(output) => {
                    let whole = audio::audio_output(output).audio_data;
                    return speech.take(sentence, decode(whole.ok_or_else(failed)?).await?, words.take());
                }
            }
        }
        Err(failed())
    })
    .await
}
/// Leaving `work` drops its request: the speech worker stops at its next part, the chat model at its
/// next token
pub(super) async fn until_stopped<T>(
    t: &Turn,
    work: impl std::future::Future<Output = Result<T, CepError>>,
) -> Result<T, CepError> {
    tokio::select! {
        made = work => made,
        _ = stopped(t) => Err(CepError::cancelled()),
    }
}
async fn stopped(t: &Turn) {
    while !t.cancelled() {
        tokio::time::sleep(CANCEL_CHECK).await;
    }
}
async fn dispatch(
    ctx: &CallCtx,
    call: &Call,
    (cancelled, held): (Arc<AtomicBool>, Held),
    m: &Models,
    input: InputSource,
) -> Result<Receiver<Result<AudioEvent, String>>, CepError> {
    let s = &m.settings;
    let speech = input.source_type == "text";
    let model = if speech { &s.tts } else { &s.stt };
    let language = if speech {
        &m.tts_language
    } else {
        &m.stt_language
    };
    let request = AudioExecuteRequest {
        task: None,
        model: Some(model.clone()),
        input_source: input,
        instruction: None,
        keep_alive: None,
        parameters: Some(AudioParameters {
            // Several languages: the recognition finds the one of this recording
            language: if speech { m.explicit } else { m.heard.is_empty() }.then(|| language.clone()),
            languages: if speech { Vec::new() } else { m.heard.clone() },
            voice_id: speech.then(|| s.voice.clone()),
            speed: s.speed.filter(|_| speech),
            ..Default::default()
        }),
    };
    let ready = match audio::dispatch_held(&ctx.state, request, Some(call), cancelled, held).await {
        Ok(r) => r,
        Err(e) => return Err(e.into_cep().await),
    };
    if ready.model != *model {
        return Err(failed());
    }
    Ok(ready.events)
}
pub(super) async fn encode(pcm: Vec<i16>) -> Result<InputSource, CepError> {
    tokio::task::spawn_blocking(move || {
        let data: Vec<f32> = pcm.iter().map(|&v| v as f32 / 32768.).collect();
        let data = cluaiz_media::wav::encode_data_uri(&data, RATE as u32, MediaLimits::default())
            .map_err(|_| failed())?;
        Ok(InputSource {
            source_type: "audio".into(),
            data,
        })
    })
    .await
    .map_err(|_| failed())?
}
async fn decode(uri: String) -> Result<(u32, Vec<i16>), CepError> {
    tokio::task::spawn_blocking(move || {
        // 4096 characters are about five minutes of speech, 20 MB at 24 kHz
        if uri.len() as u64 > MediaLimits::default().max_input_bytes() {
            return Err(failed());
        }
        let (_, b64) = uri.split_once(",").ok_or_else(failed)?;
        let data = STANDARD.decode(b64).map_err(|_| failed())?;
        let audio = cluaiz_media::audio::decode_audio(data, MediaLimits::default())
            .map_err(|_| failed())?;
        if audio.channels() != 1 || audio.samples().is_empty() {
            return Err(failed());
        }
        let pcm = audio
            .samples()
            .iter()
            .map(|s| (s * 32768.).round() as i16)
            .collect();
        Ok((audio.sample_rate(), pcm))
    })
    .await
    .map_err(|_| failed())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logged_reason_holds_nothing_in_quotes() {
        for (reason, logged) in [
            (
                "No TTS spoken form for symbol '+' in language en",
                "No TTS spoken form for symbol '…' in language en",
            ),
            (
                r"No TTS spoken form for symbol '\'' in language en",
                "No TTS spoken form for symbol '…' in language en",
            ),
            (
                r#"Voice file not found: "C:\\Users\\me\\v.bin". Look"#,
                "Voice file not found: \"…\". Look",
            ),
            ("The model's file is missing", "The model's file is missing"),
            ("Bad token \"my key", "Bad token \"…"),
            (
                "Insufficient live RAM: 2.1 GB free",
                "Insufficient live RAM: 2.1 GB free",
            ),
        ] {
            assert_eq!(without_quoted(reason), logged);
        }
    }
}
