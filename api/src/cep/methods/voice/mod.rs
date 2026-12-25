//! `voice.*`: push-to-talk calls on an existing chat. Each registry owns one pool of calls that expire
//! without their client. The rules are in `api/src/voice/`; these files connect them to the models.
mod access;
mod aside;
mod control;
mod hands;
mod hearing;
mod hub;
pub mod making;
mod media;
mod models;
mod params;
mod pipeline;
mod recheck;
mod report;
mod say;
mod stream;
mod warm;
mod work;
mod worker;
use crate::{cep::CallCtx, voice::policy};
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use control::Command;
use hub::{Hub, Pool, Wanted};
use params::*;
use serde_json::{json, Value};

async fn start(
    hub: Hub,
    jobs: work::Shared,
    ctx: CallCtx,
    call: Call,
    p: Start,
) -> Result<Value, CepError> {
    if p.version != 1 {
        return Err(access::invalid("version", "This Engine speaks version 1"));
    }
    let owner = access::owner(&call, &p.session_id, &policy::CALL).await?;
    if owner.project != p.project_id {
        return Err(access::invalid(
            "project_id",
            "Not the project of this chat",
        ));
    }
    let models = p.settings.resolve(&ctx, &call).await?;
    let desk = work::Desk { hub: hub.clone(), jobs: jobs.clone(), ctx: ctx.clone() };
    access::refresh(&call, &owner, &policy::CALL).await?;
    let shared_user = !ctx.state.permission_schema.read().await.api_auth.required;
    let limits = cluaiz_core::Settings::current().voice;
    let (request_id, digest, take_over) = (p.request_id, call.digest, p.take_over);
    let (caller, speaker) = (owner.clone(), call.clone());
    let (made, greeting) = tokio::sync::oneshot::channel();
    let warm = warm::models(desk.clone(), call.clone(), owner.clone(), models.clone(), greeting);
    let wanted = Wanted {
        owner,
        request_id,
        digest,
        models,
        take_over,
    };
    // Held until the call is open, and taken before the hub as `work.start` does: a job and a call
    // that start together cannot both miss the other's model
    let mut jobs = jobs.lock().await;
    if let Some(jobs) = jobs.as_mut().filter(|_| !wanted.models.cloud) {
        jobs.admit_call(&wanted.models.settings.chat)?;
    }
    let mut lock = hub.lock().await;
    if lock.is_none() {
        *lock = Some(Pool::open(call.shared.tasks.clone(), &hub)?);
    }
    let pool = lock.as_mut().ok_or_else(access::missing)?;
    let (reply, new) = pool.start(wanted, &limits, shared_user)?;
    if let Some((lease, greets)) = new {
        tokio::spawn(warm);
        tokio::spawn(say::serve(desk, speaker, caller, lease, greets.then_some(made)));
    }
    Ok(reply)
}
/// `extra` with the IDs every method of an open call takes, and the error they share
fn meta(scope: Scope, help: &'static str, extra: Value, result: Value) -> Meta {
    let mut params = json!({"call_id":"00000000-0000-4000-8000-000000000001","lease_id":"00000000-0000-4000-8000-000000000002"});
    if let (Some(all), Value::Object(extra)) = (params.as_object_mut(), extra) {
        all.extend(extra);
    }
    Meta::new(scope, help)
        .error(
            -32004,
            "call_not_found",
            "The call ended, expired, was taken over, or belongs to someone else",
        )
        .no_mcp()
        .example(params, result)
}
fn numbered(meta: Meta) -> Meta {
    meta.error(
        -32005,
        "cmd_out_of_order",
        "Not the next command number; `data.expected_cmd` is",
    )
    .error(
        -32005,
        "request_conflict",
        "This `cmd` or `request_id` was used for another command",
    )
}
pub fn register(reg: &mut Registry<CallCtx>) {
    let hub = Hub::default();
    let jobs = work::Shared::default();
    work::register(reg, hub.clone(), jobs.clone());
    let (h, j) = (hub.clone(), jobs.clone());
    reg.add(
        "voice.start",
        Meta::new(Scope::Exec, "Start a push-to-talk call on a chat, with installed speech models")
            .error(-32005, "chat_has_call", "The chat has an open call; `data.own` tells whether it is yours and `take_over` works")
            .error(-32005, "voice_limit", "The user has `voice.max_calls_per_user` open calls")
            .error(-32005, "voice_busy", "The Engine has `voice.max_calls` open calls")
            .error(-32004, "model_not_found", "A model is not installed; `data.role` is stt, chat or tts")
            .error(-32005, "unknown_voice", "The speech model has no such voice")
            .error(-32005, "unsupported_language", "The recognition model does not declare the language in this script")
            .error(-32005, "script_required", "The recognition model reads the language in several scripts and `language` names none")
            .error(-32005, "other_model", "A background job runs with another chat model (`data.model`)")
            .error(-32005, "request_conflict", "This `request_id` was used for another call")
            .no_mcp()
            .example(
                json!({"version":1,"request_id":"begin","session_id":"chat","settings":{"stt":"recognizer","tts":"speaker","chat":"assistant","language":"fr","voice":"default"}}),
                json!({"call_id":"00000000-0000-4000-8000-000000000001","lease_id":"00000000-0000-4000-8000-000000000002","state":"listening","epoch":1,"next_seq":1}),
            ),
        move |ctx, call, p| start(h.clone(), jobs.clone(), ctx, call, p),
    );
    let h = hub.clone();
    reg.add(
        "voice.input",
        meta(
            Scope::Exec,
            "Send the next packet of microphone audio",
            json!({"epoch":1,"seq":1,"pcm_b64":"AAA=","final":true}),
            json!({"accepted_seq":1,"credit_frames":8}),
        )
        .error(
            -32005,
            "packet_gap",
            "Not the next packet; `data.expected_seq` is its number",
        )
        .error(
            -32005,
            "packet_conflict",
            "This packet number had other content",
        )
        .error(
            -32005,
            "stale_epoch",
            "The packet is from before a pause; `data.epoch` is the current epoch",
        )
        .error(
            -32005,
            "not_listening",
            "The call answers or is paused (`data.state`)",
        )
        .error(-32005, "too_long", "60 s are recorded: send a final packet")
        .error(
            -32005,
            "invalid_packet",
            "Not whole frames of 512 samples, or more than 8",
        )
        .stream_packet(),
        move |ctx, call, p| {
            let desk = work::Desk { hub: h.clone(), jobs: j.clone(), ctx };
            control::input(desk, call, p)
        },
    );
    let h = hub.clone();
    reg.add(
        "voice.events",
        meta(
            Scope::Read,
            "Wait for what happens in the call: text, state and speech to play",
            json!({"after":2,"generation":1,"after_chunk":4,"limit":16,"wait_ms":10000}),
            json!({"events":[{"id":3,"type":"answer.final","generation":1,"data":{"text":"It is noon."}}],"audio":[],"next":3,"latest":3,"state":"processing","epoch":1,"turn":1,"generation":1}),
        )
        .error(-32005, "cursor_expired", "`after` is older than the events the Engine keeps; go on from `data.latest`"),
        move |_, call, p| control::events(h.clone(), call, p),
    );
    let h = hub.clone();
    reg.add(
        "voice.played",
        meta(
            Scope::Exec,
            "Report how much of a chunk was heard",
            json!({"generation":1,"chunk":1,"samples":32,"complete":true}),
            json!({"through_chunk":1,"samples":32}),
        )
        .error(-32005, "stale_turn", "The turn is over; drop its chunks")
        .error(
            -32005,
            "chunk_out_of_order",
            "Not the next chunk; `data.expected_chunk` is",
        )
        .error(
            -32005,
            "invalid_samples",
            "Fewer samples than before, or more than the chunk has",
        )
        .stream_packet(),
        move |_, call, p| control::played(h.clone(), call, p),
    );
    let h = hub.clone();
    reg.add(
        "voice.change",
        meta(
            Scope::Exec,
            "Change how the open call talks",
            json!({"update_after_ms":60000,"speed":1.2}),
            json!({"update_after_ms":60000,"speed":1.2}),
        )
        .idempotent(true),
        move |_, call, p| control::change(h.clone(), call, p),
    );
    let h = hub.clone();
    reg.add(
        "voice.interrupt",
        numbered(meta(
            Scope::Exec,
            "Stop the current turn and listen again",
            json!({"cmd":1,"request_id":"stop","generation":1,"turn":1,"reason":"manual"}),
            json!({"state":"listening","epoch":1,"stopped_generation":1}),
        ))
        .error(
            -32005,
            "stale_turn",
            "Not the current turn (`data.turn`, `data.generation`)",
        ),
        move |_, call, p| control::command(h.clone(), call, Command::Interrupt(p)),
    );
    let h = hub.clone();
    reg.add(
        "voice.pause",
        numbered(meta(
            Scope::Exec,
            "Stop the microphone and the current turn",
            json!({"cmd":1,"request_id":"pause","reason":"mute"}),
            json!({"state":"paused","epoch":2,"stopped_generation":null}),
        ))
        .error(-32005, "wrong_state", "The call is paused already"),
        move |_, call, p| control::command(h.clone(), call, Command::Pause(p)),
    );
    let h = hub.clone();
    reg.add(
        "voice.resume",
        numbered(meta(
            Scope::Exec,
            "Listen again after a pause",
            json!({"cmd":2,"request_id":"resume"}),
            json!({"state":"listening","epoch":2,"stopped_generation":null}),
        ))
        .error(-32005, "wrong_state", "The call is not paused"),
        move |_, call, p| control::command(h.clone(), call, Command::Resume(p)),
    );
    reg.add(
        "voice.end",
        meta(
            Scope::Exec,
            "End the call",
            json!({}),
            json!({"state":"ended"}),
        )
        .idempotent(true),
        move |_, call, p| control::end(hub.clone(), call, p),
    );
}
