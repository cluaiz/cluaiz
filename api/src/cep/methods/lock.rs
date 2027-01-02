//! `lock.*`: the caller's PIN or pattern and what it stands before ([`cluaiz_agents::memory::lock`]). Every other
//! method refuses a locked thing with [`closed`]. None of these is offered to an AI tool: a person gives the PIN.

use super::orgs::{blocking, Empty};
use super::sessions::user_of;
use crate::cep::CallCtx;
use cluaiz_agents::memory::lock::{self, Bar, Kind, Proof, Refused, Thing};
use cluaiz_cep::{error::FORBIDDEN, Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
enum Form {
    Pin,
    Pattern,
}

impl From<Form> for Kind {
    fn from(form: Form) -> Self {
        match form { Form::Pin => Self::Pin, Form::Pattern => Self::Pattern }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetUp {
    /// `pin` or `pattern`
    kind: Form,
    /// The PIN (4 to 12 digits), or the dots of the pattern in their order (4 to 9 different digits 1 to 9)
    secret: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Change {
    /// `pin` or `pattern`, for the new one
    kind: Form,
    /// The new PIN or pattern
    new_secret: String,
    /// The PIN or pattern until now
    #[serde(default)]
    secret: Option<String>,
    /// In place of `secret`: the recovery code from `lock.set_up`
    #[serde(default)]
    recovery_code: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// The PIN or pattern
    secret: String,
    /// Whether the App asks for it at its start
    #[serde(default)]
    app: Option<bool>,
    /// Minutes without use until an open thing is locked again (1 to 1440, at first 15)
    #[serde(default)]
    open_minutes: Option<u32>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Given {
    /// The PIN or pattern
    secret: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct What {
    /// `chat:<session id>`, `project:<id>` or `org:<id>`
    thing: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WhatGiven {
    /// `chat:<session id>`, `project:<id>` or `org:<id>`
    thing: String,
    /// The PIN or pattern
    secret: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Close {
    /// `chat:<session id>`, `project:<id>` or `org:<id>`; everything the caller has open when left out
    #[serde(default)]
    thing: Option<String>,
}

/// The refusal of a locked thing: `data.thing` is what has to be opened, `data.yours` whether the caller can
pub(super) fn closed(bar: &Bar, user: &str) -> CepError {
    let yours = bar.by == user;
    let what = if yours { "open it with `lock.open`" } else { "only the user who locked it opens it" };
    let data = json!({ "type": "locked", "needs": "pin", "thing": bar.thing.to_string(), "locked_by": bar.by, "yours": yours });
    CepError::new(FORBIDDEN, format!("Locked ({}): {what}", bar.thing), Some(data))
}

fn refused(error: Refused) -> CepError {
    let text = error.to_string();
    let forbidden = |kind: &str, extra: Value| {
        let mut data = json!({ "type": kind });
        if let (Some(data), Value::Object(extra)) = (data.as_object_mut(), extra) { data.extend(extra); }
        CepError::new(FORBIDDEN, text.clone(), Some(data))
    };
    match error {
        Refused::Wrong { left } => forbidden("wrong_pin", json!({ "tries_left": left })),
        Refused::Wait { seconds } => forbidden("pin_wait", json!({ "wait_seconds": seconds })),
        Refused::NotYours => forbidden("forbidden", json!({ "needs": "owner" })),
        Refused::NoPin => CepError::conflict("no_pin", text),
        Refused::HasPin => CepError::conflict("pin_exists", text),
        Refused::NotLocked => CepError::conflict("not_locked", text),
        Refused::NoThing => CepError::not_found("thing_not_found", text),
        Refused::BadPin | Refused::Personal => CepError::invalid_params(text, Vec::new(), None),
        Refused::Store(error) => CepError::unavailable("lock_not_saved", format!("{error:#}")),
    }
}

fn thing_of(text: &str) -> Result<Thing, CepError> {
    Thing::parse(text).ok_or_else(|| refused(Refused::NoThing))
}

/// What both the wrong PIN and the wait look like in the reference
fn tried(meta: Meta) -> Meta {
    meta.no_mcp()
        .error(-32002, "wrong_pin", "The PIN or pattern is wrong; `data.tries_left` before a wait")
        .error(-32002, "pin_wait", "Too many wrong tries: nothing is looked at for `data.wait_seconds` (30 s after the fifth, then 1, 5, 15 and 60 minutes)")
        .error(-32005, "no_pin", "The caller has no PIN yet")
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "lock.status",
            Meta::new(Scope::Read, "Whether the caller has a PIN or pattern, and what they have locked with it; never the PIN")
                .no_mcp()
                .example(json!({}), json!({ "kind": "pin", "app": false, "open_minutes": 15, "wait_seconds": 0, "things": [{ "thing": "chat:s_20270102_101500_k3p9", "since": "2027-01-02T10:20:00.000Z", "open": false }] })),
            |_: CallCtx, call: Call, _: Empty| async move {
                let user = user_of(&call);
                blocking(move || lock::status(&user).map(|status| json!(status)).map_err(|error| refused(error.into()))).await
            },
        )
        .add(
            "lock.set_up",
            Meta::new(Scope::Write, "The first PIN or pattern of the caller, for everything they lock. The recovery code in the reply is shown this once")
                .no_mcp()
                .error(-32005, "pin_exists", "There is one already: `lock.change`")
                .error(-32602, "invalid_params", "Not 4 to 12 digits, or not 4 to 9 different dots")
                .example(json!({ "kind": "pin", "secret": "4821" }), json!({ "recovery_code": "7KQM-2FXD-PA9R-WT4H" })),
            |_: CallCtx, call: Call, p: SetUp| async move {
                let user = user_of(&call);
                blocking(move || {
                    cluaiz_agents::memory::directory::ensure_user(&user).map_err(|error| refused(error.into()))?;
                    Ok(json!({ "recovery_code": lock::set_up(&user, p.kind.into(), &p.secret).map_err(refused)? }))
                })
                .await
            },
        )
        .add(
            "lock.change",
            tried(Meta::new(Scope::Write, "A new PIN or pattern, with the one until now or with the recovery code. What is locked stays locked and keeps its content. After the recovery code there is a new code"))
                .error(-32602, "invalid_params", "Send `secret` or `recovery_code`, not both; or the new one has the wrong form")
                .example(json!({ "kind": "pattern", "new_secret": "14789", "recovery_code": "7KQM-2FXD-PA9R-WT4H" }), json!({ "changed": true, "recovery_code": "M3VC-8HTE-XJ6Y-RB2N" })),
            |_: CallCtx, call: Call, p: Change| async move {
                let user = user_of(&call);
                blocking(move || {
                    let proof = match (&p.secret, &p.recovery_code) {
                        (Some(secret), None) => Proof::Pin(secret),
                        (None, Some(code)) => Proof::Recovery(code),
                        _ => return Err(CepError::invalid_params("Send `secret` or `recovery_code`", Vec::new(), None)),
                    };
                    let code = lock::change(&user, proof, p.kind.into(), &p.new_secret).map_err(refused)?;
                    Ok(json!({ "changed": true, "recovery_code": code }))
                })
                .await
            },
        )
        .add(
            "lock.settings",
            tried(Meta::new(Scope::Write, "Whether the App asks for the PIN at its start, and after how many minutes without use an open thing is locked again"))
                .example(json!({ "secret": "4821", "app": true, "open_minutes": 30 }), json!({ "saved": true })),
            |_: CallCtx, call: Call, p: Settings| async move {
                let user = user_of(&call);
                blocking(move || lock::settings(&user, &p.secret, p.app, p.open_minutes).map(|()| json!({ "saved": true })).map_err(refused)).await
            },
        )
        .add(
            "lock.check",
            tried(Meta::new(Scope::Write, "Whether the PIN is right; opens nothing (the locked App asks)"))
                .example(json!({ "secret": "4821" }), json!({ "right": true })),
            |_: CallCtx, call: Call, p: Given| async move {
                let user = user_of(&call);
                blocking(move || lock::check(&user, &p.secret).map(|()| json!({ "right": true })).map_err(refused)).await
            },
        )
        .add(
            "lock.add",
            Meta::new(Scope::Write, "Locks a chat or project of the caller, or an organisation for the caller alone, at once. Nobody opens, reads, renames or deletes a locked chat or project, by the API, an AI tool or an automation either")
                .no_mcp()
                .idempotent(true)
                .error(-32005, "no_pin", "The caller has no PIN yet: `lock.set_up`")
                .error(-32004, "thing_not_found", "No such chat, project or organisation for the caller")
                .error(-32002, "forbidden", "Only the owner of a chat or project locks it (`data.needs: \"owner\"`)")
                .error(-32602, "invalid_params", "Personal is not locked as an organisation; the App has its own lock (`lock.settings`)")
                .example(json!({ "thing": "project:prj_9d41f0a7c3be2586" }), json!({ "thing": "project:prj_9d41f0a7c3be2586", "locked": true })),
            |_: CallCtx, call: Call, p: What| async move {
                let user = user_of(&call);
                blocking(move || {
                    lock::add(&user, &thing_of(&p.thing)?).map_err(refused)?;
                    Ok(json!({ "thing": p.thing, "locked": true }))
                })
                .await
            },
        )
        .add(
            "lock.delete",
            tried(Meta::new(Scope::Write, "Takes the lock off a thing for good"))
                .error(-32005, "not_locked", "The caller has not locked it")
                .example(json!({ "thing": "project:prj_9d41f0a7c3be2586", "secret": "4821" }), json!({ "thing": "project:prj_9d41f0a7c3be2586", "locked": false })),
            |_: CallCtx, call: Call, p: WhatGiven| async move {
                let user = user_of(&call);
                blocking(move || {
                    lock::remove(&user, &thing_of(&p.thing)?, &p.secret).map_err(refused)?;
                    Ok(json!({ "thing": p.thing, "locked": false }))
                })
                .await
            },
        )
        .add(
            "lock.open",
            tried(Meta::new(Scope::Write, "Opens a locked thing for the caller until they did not use it for `open_minutes`, called `lock.close`, or the Engine started again"))
                .error(-32005, "not_locked", "The caller has not locked it")
                .example(json!({ "thing": "chat:s_20270102_101500_k3p9", "secret": "4821" }), json!({ "thing": "chat:s_20270102_101500_k3p9", "open_minutes": 15 })),
            |_: CallCtx, call: Call, p: WhatGiven| async move {
                let user = user_of(&call);
                blocking(move || {
                    let minutes = lock::open(&user, &thing_of(&p.thing)?, &p.secret).map_err(refused)?;
                    Ok(json!({ "thing": p.thing, "open_minutes": minutes }))
                })
                .await
            },
        )
        .add(
            "lock.close",
            Meta::new(Scope::Write, "Closes what the caller has opened: one thing, or all of them")
                .no_mcp()
                .idempotent(true)
                .example(json!({}), json!({ "closed": true })),
            |_: CallCtx, call: Call, p: Close| async move {
                let thing = p.thing.as_deref().map(thing_of).transpose()?;
                lock::close(&user_of(&call), thing.as_ref());
                Ok(json!({ "closed": true }))
            },
        )
        .add(
            "lock.turn_off",
            tried(Meta::new(Scope::Write, "Ends the caller's PIN and takes the lock off everything they locked"))
                .example(json!({ "secret": "4821" }), json!({ "turned_off": true })),
            |_: CallCtx, call: Call, p: Given| async move {
                let user = user_of(&call);
                blocking(move || lock::turn_off(&user, &p.secret).map(|()| json!({ "turned_off": true })).map_err(refused)).await
            },
        );
}
