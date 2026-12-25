use super::{access::*, hub::Lane, media::Part, params::Events, pipeline::Job};
use crate::voice::{call::Call, playback::Error, refusal::conflict};
use base64::{engine::general_purpose::STANDARD, Engine};
use cluaiz_cep::CepError;
use cluaiz_runtime::onnx_host::WordTime;
use serde_json::{json, Value};
use std::collections::VecDeque;
use tokio::{
    sync::mpsc::{error::TryRecvError, UnboundedReceiver},
    time::Duration,
};
impl Job {
    /// Queues the speech while it is made, in the order of its parts, until `parts` closes. `false`:
    /// nothing came, so nothing plays.
    pub(super) async fn stream(
        &self,
        mut parts: UnboundedReceiver<Part>,
    ) -> Result<bool, CepError> {
        let Some(first) = parts.recv().await else {
            return Ok(false);
        };
        let rate = first.rate;
        self.change(|c, v| {
            let started = c.start_audio(&self.turn, rate);
            started.map_err(|_| CepError::unavailable("voice_media", "Unusable sample rate"))?;
            v.rate = rate;
            // From its first sound on, a report counts as told
            v.telling = None;
            Ok(())
        })
        .await?;
        self.words(first.sentence, &first.words).await?;
        let mut sentence = first.sentence;
        let mut ready = VecDeque::from(first.pcm);
        // The first part of the next sentence: a chunk belongs to one sentence
        let mut next: Option<Part> = None;
        let mut ended = false;
        loop {
            while !ended && next.is_none() {
                match parts.try_recv() {
                    Ok(part) if part.sentence == sentence => {
                        self.words(sentence, &part.words).await?;
                        ready.extend(part.pcm)
                    }
                    Ok(part) => next = Some(part),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => ended = true,
                }
            }
            if ready.is_empty() && !ended {
                if next.is_none() {
                    next = parts.recv().await;
                }
                match next.take() {
                    Some(part) => {
                        sentence = part.sentence;
                        self.words(sentence, &part.words).await?;
                        ready.extend(part.pcm);
                    }
                    None => ended = true,
                }
                continue;
            }
            if ready.is_empty() {
                // The end came after the last samples were sent. Holding samples back for it would cut
                // a word in two wherever the model is slow, so 10 ms of silence carry the mark
                ready.resize((rate / 100).max(1) as usize, 0);
            }
            let size = ready.len().min((rate / 10).max(1) as usize);
            let part: Vec<i16> = ready.drain(..size).collect();
            let last = ended && ready.is_empty();
            self.queue(sentence, &part, last).await?;
            if last {
                return Ok(true);
            }
        }
    }
    /// Tells the client when words of a sentence are heard, before it gets their sound
    async fn words(&self, sentence: u32, words: &[WordTime]) -> Result<(), CepError> {
        if words.is_empty() {
            return Ok(());
        }
        let words: Vec<_> = words.iter().map(|w| json!([w.word, w.start_ms, w.end_ms])).collect();
        self.change(|_, v| {
            v.push("answer.words", json!({ "sentence": sentence, "words": words }));
            Ok(())
        })
        .await
    }
    /// Waits while the client has two seconds of sound that it did not play yet
    async fn queue(&self, sentence: u32, part: &[i16], last: bool) -> Result<(), CepError> {
        loop {
            let wait = self
                .change(|c, v| match c.queue(&self.turn, part, last) {
                    Ok(chunk) => {
                        if v.sentences.last().is_none_or(|s| s.1 != sentence) {
                            v.sentences.push((chunk, sentence));
                        }
                        v.notify.notify_waiters();
                        Ok(None)
                    }
                    Err(Error::Full) => Ok(Some(v.notify.clone())),
                    _ => Err(over()),
                })
                .await?;
            let Some(wait) = wait else { return Ok(()) };
            let _ = tokio::time::timeout(Duration::from_millis(100), wait.notified()).await;
        }
    }
}
/// Whether a reply of `voice.events` is worth sending now
#[derive(Clone, Copy, PartialEq)]
pub(super) enum News {
    Nothing,
    /// A little more sound for a client that still has enough to play
    Little,
    Send,
}
/// One reply of `voice.events`, and whether it holds something this client does not have yet.
/// `Playback` keeps at most 2 s, so a reply does too.
pub(super) fn page(c: &Call, v: &mut Lane, p: &Events) -> Result<(Value, News), CepError> {
    let (after, limit) = (p.after.unwrap_or(0), p.limit.unwrap_or(32));
    let oldest = v.dropped;
    if !(1..=64).contains(&limit) {
        return Err(invalid("limit", "1 to 64"));
    }
    if p.after_chunk.is_some() != p.generation.is_some() {
        return Err(invalid(
            "after_chunk",
            "Send it together with its generation",
        ));
    }
    if after > v.latest || after < oldest {
        let now = json!({ "latest": v.latest, "oldest": oldest });
        return Err(conflict("cursor_expired", "Go on from `latest`", now));
    }
    // A replaced event leaves a gap in the IDs
    let id = |e: &Value| e["id"].as_u64().unwrap_or(0);
    let skip = v.events.partition_point(|e| id(e) <= after);
    let events: Vec<_> = v.events.iter().skip(skip).take(limit).collect();
    let next = events.last().map_or(after, |e| id(e));
    let next = if skip + events.len() == v.events.len() { v.latest } else { next };
    let mut news = if events.is_empty() {
        News::Nothing
    } else {
        News::Send
    };
    let generation = v.turn.as_ref().map_or(0, |t| t.generation);
    // Chunks count from 1 in each generation, so a cursor of another one starts at the beginning
    let have = p.after_chunk.filter(|_| p.generation == Some(generation));
    let mut audio = Vec::new();
    if let Some(out) = c.output().filter(|_| next == v.latest) {
        let known = if p.after_chunk.is_some() {
            have.unwrap_or(0)
        } else {
            v.sent
        };
        // Samples the client has and did not play, and samples it does not have
        let (mut left, mut fresh, mut ends) = (0, 0, false);
        for (id, samples, last) in out.pending(c.session(), 0) {
            if id > known {
                fresh += samples.len();
                ends |= last;
            } else {
                left += samples.len();
            }
            if id <= have.unwrap_or(0) {
                continue;
            }
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let sentence = v.sentences.iter().rev().find(|s| s.0 <= id).map(|s| s.1);
            audio.push(
                json!({"chunk":id,"rate":v.rate,"pcm_b64":STANDARD.encode(bytes),
                "last":last,"sentence":sentence}),
            );
        }
        let enough = v.rate as usize / 2;
        if fresh > 0 && news == News::Nothing {
            let little = !ends && fresh < enough && left >= enough;
            news = if little { News::Little } else { News::Send };
        }
    }
    let state = format!("{:?}", c.session().state()).to_lowercase();
    let turn = v.turn.as_ref().map_or(0, |t| t.number);
    let reply = json!({"events":events,"audio":audio,"next":next,"latest":v.latest,"state":state,
        "epoch":c.session().epoch(),"turn":turn,"generation":generation});
    Ok((reply, news))
}
