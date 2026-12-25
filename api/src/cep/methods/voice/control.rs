use super::{
    access::*,
    hearing::Hearing,
    hub::Hub,
    params::*,
    pipeline::{Heard, Job},
    report,
    stream::{page, News},
    work::Desk,
};
use crate::{
    voice::{
        call::Packet,
        frames::RATE,
        leases::Lease,
        playback::Error,
        policy,
        refusal::{conflict, packet},
        session::Owner,
        CLOSING,
    },
};
use base64::{engine::general_purpose::STANDARD, Engine};
use cluaiz_cep::{Call, CepError};
use serde_json::{json, Value};
use tokio::time::{Duration, Instant};
use uuid::Uuid;
/// A packet of 4096 samples in base64
const MAX_PACKET_B64: usize = 10924;
/// The longest wait of one `voice.events`; `voice.lease_seconds` is longer
const MAX_WAIT_MS: u64 = 30_000;
/// Texts that were read aloud outside the call, and the characters of one
const ALOUD: (usize, usize) = (8, 4096);
/// A client without a chunk cursor may have lost a reply: it gets the same chunks again after this
const SEND_AGAIN: Duration = Duration::from_secs(1);
/// A chunk is a tenth of a second, and each one played makes room for the next. While the client has half
/// a second to play, new sound is collected up to this long, so it need not ask ten times a second
const COLLECT: Duration = Duration::from_millis(500);

fn lease(call_id: &str, lease_id: &str) -> Result<Lease, CepError> {
    let id = |path: &str, s: &str| {
        Uuid::parse_str(s).map_err(|_| invalid(path, "Not an ID from voice.start"))
    };
    Ok(Lease {
        call: id("call_id", call_id)?,
        client: id("lease_id", lease_id)?,
    })
}
/// The lease alone is no permission: the caller must be the call's user and still reach the chat.
async fn open(
    hub: &Hub,
    call: &Call,
    call_id: &str,
    lease_id: &str,
) -> Result<(Lease, Owner), CepError> {
    let l = lease(call_id, lease_id)?;
    let lock = hub.lock().await;
    let o = lock
        .as_ref()
        .ok_or_else(missing)?
        .owner(&l, &call.principal.id)?;
    drop(lock);
    refresh(call, &o, &policy::CALL).await?;
    Ok((l, o))
}
pub(super) async fn input(desk: Desk, call: Call, p: Input) -> Result<Value, CepError> {
    let (l, o) = open(&desk.hub, &call, &p.call_id, &p.lease_id).await?;
    let pcm = Some(&p.pcm_b64)
        .filter(|s| s.len() <= MAX_PACKET_B64)
        .and_then(|s| STANDARD.decode(s).ok())
        .ok_or_else(|| invalid("pcm_b64", "Send base64 of at most 4096 samples"))?;
    if p.heard.len() > ALOUD.0 || p.heard.iter().any(|t| t.chars().count() > ALOUD.1) {
        return Err(invalid("heard", "At most 8 texts of 4096 characters"));
    }
    let mut guard = desk.hub.lock().await;
    let (c, v) = guard.as_mut().ok_or_else(missing)?.pair(&o, &l)?;
    // The user speaks before the first sound of what the call says by itself: the user goes first
    let next = (p.epoch, p.seq) == (c.session().epoch(), c.expected_seq());
    let unheard = v.turn.as_ref().map(|t| t.generation).filter(|_| next && (v.telling.is_some() || v.saying));
    if unheard.is_some_and(|generation| c.interrupt(generation)) {
        report::step_back(v);
        v.push("voice.stop", json!({"reason":"speech"}));
        v.reset();
    }
    let accepted = c.input(p.epoch, p.seq, &pcm, p.end);
    let accepted = accepted.map_err(|e| packet(&e, c))?;
    v.quiet_since = std::time::Instant::now();
    v.check.hold();
    if matches!(accepted, Packet::Accepted) {
        let of = (p.epoch, c.session().generation());
        Hearing::packet(v, of, (p.seq, &pcm), (&desk, &call));
    }
    if let Packet::Transcribe(turn, samples) = accepted {
        v.turn = Some(turn.clone());
        let ended = std::time::Instant::now();
        let length = Duration::from_secs_f64(samples.len() as f64 / RATE as f64);
        v.sounding = v.echo.during(ended.checked_sub(length).unwrap_or(ended), ended, &p.heard);
        let samples = v.words.hear(samples);
        let ahead = v.hearing.take().map(|h| (h, pcm.len() / 2));
        // One line per turn: this packet starts the models
        call.audit();
        let job = Job {
            desk: desk.clone(),
            call,
            lease: l,
            owner: o,
            turn,
        };
        tokio::spawn(job.run(Heard::Samples(samples, ahead)));
    }
    Ok(json!({"accepted_seq":p.seq,"credit_frames":8}))
}
pub(super) async fn events(hub: Hub, call: Call, p: Events) -> Result<Value, CepError> {
    let wait_ms = p.wait_ms.unwrap_or(0);
    if wait_ms > MAX_WAIT_MS {
        return Err(invalid("wait_ms", "At most 30000"));
    }
    let (from, mut closing) = (Instant::now(), std::pin::pin!(CLOSING.notified()));
    closing.as_mut().enable();
    let mut deadline = from + Duration::from_millis(wait_ms);
    let mut collecting = None;
    loop {
        let (l, o) = open(&hub, &call, &p.call_id, &p.lease_id).await?;
        let mut guard = hub.lock().await;
        let (c, v) = guard.as_mut().ok_or_else(missing)?.pair(&o, &l)?;
        let (reply, news) = page(c, v, &p)?;
        if reply["audio"].as_array().is_some_and(|a| !a.is_empty()) {
            deadline = deadline.min(from + SEND_AGAIN);
        }
        if news == News::Little {
            deadline = deadline.min(*collecting.get_or_insert_with(Instant::now) + COLLECT);
        }
        if news == News::Send || Instant::now() >= deadline {
            let chunks = reply["audio"].as_array();
            let last = chunks.and_then(|a| a.last()?["chunk"].as_u64());
            v.sent = v.sent.max(last.unwrap_or(0));
            return Ok(reply);
        }
        let mut wait = Box::pin(v.notify.clone().notified_owned());
        wait.as_mut().enable();
        drop(guard);
        tokio::select! {
            _ = tokio::time::timeout_at(deadline, wait) => {}
            _ = &mut closing => deadline = Instant::now(),
        }
    }
}
pub(super) async fn played(hub: Hub, call: Call, p: Played) -> Result<Value, CepError> {
    let (l, o) = open(&hub, &call, &p.call_id, &p.lease_id).await?;
    let mut guard = hub.lock().await;
    let (c, v) = guard.as_mut().ok_or_else(missing)?.pair(&o, &l)?;
    let heard = json!({"through_chunk":p.chunk,"samples":p.samples});
    if v.ack == Some(call.digest) {
        return Ok(heard);
    }
    let turn = v.turn.clone().filter(|t| t.generation == p.generation);
    let turn = turn.ok_or_else(|| stale_turn(v))?;
    let next = c
        .output()
        .and_then(|out| out.pending(c.session(), 0).next().map(|part| part.0));
    let refused = |e| {
        let (reason, message) = match e {
            Error::Stale => ("stale_turn", "This turn is over"),
            Error::OutOfOrder => ("chunk_out_of_order", "Acknowledge the chunks in order"),
            _ => (
                "invalid_samples",
                "Samples must grow, up to the chunk's length",
            ),
        };
        conflict(reason, message, json!({ "expected_chunk": next }))
    };
    if p.chunk > v.sent {
        return Err(refused(Error::OutOfOrder));
    }
    let done = c.played(&turn, p.chunk, p.samples, p.complete);
    let done = done.map_err(refused)?;
    v.ack = Some(call.digest);
    if let Some(&(_, sentence)) = v.sentences.iter().rev().find(|s| s.0 <= p.chunk) {
        let length = Duration::from_secs_f64(p.samples as f64 / f64::from(v.rate.max(1)));
        v.echo.heard(sentence, std::time::Instant::now(), length);
    }
    if done {
        v.push("voice.listen", Value::Null);
        v.reset();
    }
    v.notify.notify_waiters();
    Ok(heard)
}
/// New settings for the rest of the call
pub(super) async fn change(hub: Hub, call: Call, p: Change) -> Result<Value, CepError> {
    let (l, o) = open(&hub, &call, &p.call_id, &p.lease_id).await?;
    let mut guard = hub.lock().await;
    let (_, v) = guard.as_mut().ok_or_else(missing)?.pair(&o, &l)?;
    let mut settings = v.models.settings.clone();
    settings.update_after_ms = p.update_after_ms.or(settings.update_after_ms);
    settings.speed = p.speed.or(settings.speed);
    settings.check_talk(v.models.paced)?;
    v.models.settings = settings;
    Ok(json!({"update_after_ms":v.models.settings.update_after(),"speed":v.models.settings.speed.unwrap_or(1.0)}))
}
pub(super) enum Command {
    Interrupt(Interrupt),
    Pause(Pause),
    Resume(Resume),
}
impl Command {
    fn head(&self) -> (&str, &str, u64, &str) {
        match self {
            Command::Interrupt(p) => (&p.call_id, &p.lease_id, p.cmd, &p.request_id),
            Command::Pause(p) => (&p.call_id, &p.lease_id, p.cmd, &p.request_id),
            Command::Resume(p) => (&p.call_id, &p.lease_id, p.cmd, &p.request_id),
        }
    }
}
pub(super) async fn command(hub: Hub, call: Call, p: Command) -> Result<Value, CepError> {
    let (call_id, lease_id, cmd, key) = p.head();
    if key.trim().is_empty() || key.len() > 128 {
        return Err(invalid("request_id", "1 to 128 characters"));
    }
    let (l, o) = open(&hub, &call, call_id, lease_id).await?;
    let mut guard = hub.lock().await;
    let (c, v) = guard.as_mut().ok_or_else(missing)?.pair(&o, &l)?;
    let asked = (call.method, call.digest);
    if let Err(answer) = v.commands.admit(cmd, key, asked) {
        return answer;
    }
    let (done, event, body, stopped) = match &p {
        Command::Interrupt(p) => {
            let current = v.turn.as_ref();
            let same = current.is_some_and(|t| (t.number, t.generation) == (p.turn, p.generation));
            let reason = match p.reason {
                StopReason::Manual => "manual",
                StopReason::Speech => "speech",
            };
            let body = json!({ "reason": reason });
            (
                same && c.interrupt(p.generation),
                "voice.stop",
                body,
                Some(p.generation),
            )
        }
        Command::Pause(p) => {
            let reason = match p.reason {
                PauseReason::Mute => "mute",
                PauseReason::DeviceLost => "device_lost",
                PauseReason::Transport => "transport",
            };
            (c.pause(), "voice.stop", json!({ "reason": reason }), None)
        }
        // Resuming opens the microphone again. Only the other commands silence the client
        Command::Resume(_) => {
            let epoch = c.session().epoch();
            (c.resume(epoch), "voice.listen", Value::Null, None)
        }
    };
    let state = format!("{:?}", c.session().state()).to_lowercase();
    let answer = if done {
        match &p {
            // The user talks on: the next turn has the words of this one, and a report comes again
            Command::Interrupt(Interrupt { reason: StopReason::Speech, .. }) => {
                v.words.stopped();
                v.check.hold();
                report::step_back(v);
            }
            // The user wants no more of it
            Command::Interrupt(_) => {
                v.words.forget();
                v.check.cancel();
                v.telling = None;
            }
            _ => {
                // A closed microphone takes back nothing: work that was promised still starts
                v.words.forget();
                report::step_back(v);
            }
        }
        // A recording that was open is dropped, and what was heard of it
        v.hearing = None;
        v.forget("transcript.partial");
        v.push(event, body);
        v.reset();
        Ok(json!({"state":state,"epoch":c.session().epoch(),"stopped_generation":stopped}))
    } else if stopped.is_some() {
        Err(stale_turn(v))
    } else {
        let now = json!({ "state": state, "epoch": c.session().epoch() });
        Err(conflict(
            "wrong_state",
            "Not possible in the call's state",
            now,
        ))
    };
    v.commands.answered(cmd, key, asked, answer)
}
/// Works for the call's user even when the key or the chat no longer allows a call: ending gives
/// nothing away and frees the models.
pub(super) async fn end(hub: Hub, call: Call, p: End) -> Result<Value, CepError> {
    let l = lease(&p.call_id, &p.lease_id)?;
    let mut guard = hub.lock().await;
    guard
        .as_mut()
        .ok_or_else(missing)?
        .end(&l, &call.principal.id)?;
    Ok(json!({"state":"ended"}))
}
