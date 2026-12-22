//! Refusals a client can act on: a stable reason, and the value the Engine expected instead.
use super::{call::Call, failure::Role, frames};
use cluaiz_cep::{error, CepError};
use serde_json::{json, Value};
/// `data` holds the reason in `type` and the fields of `extra`.
pub fn conflict(reason: &str, message: &str, extra: Value) -> CepError {
    let mut data = json!({ "type": reason });
    if let (Some(data), Value::Object(extra)) = (data.as_object_mut(), extra) {
        data.extend(extra);
    }
    CepError::new(error::CONFLICT, message, Some(data))
}
/// A refused microphone packet: why, and the packet number, epoch and state the call has now.
pub fn packet(why: &frames::Error, call: &Call) -> CepError {
    let (reason, message) = match why {
        frames::Error::Stale => ("stale_epoch", "The packet belongs to an earlier epoch"),
        frames::Error::Gap(_) => ("packet_gap", "Not the next packet number"),
        frames::Error::Conflict => ("packet_conflict", "This packet number had other content"),
        frames::Error::Invalid => ("invalid_packet", "Send whole frames of 512 samples, 8 at most"),
        frames::Error::TooLong => ("too_long", "60 s is the longest utterance: send a final packet"),
        frames::Error::NotListening => ("not_listening", "The call does not listen now"),
    };
    let session = call.session();
    let state = format!("{:?}", session.state()).to_lowercase();
    let now = json!({ "expected_seq": call.expected_seq(), "epoch": session.epoch(), "state": state });
    conflict(reason, message, now)
}
/// Adds which model of the call an error is about: `stt`, `chat` or `tts`
pub fn for_role(role: Role, mut error: CepError) -> CepError {
    let data = error.data.get_or_insert_with(|| json!({}));
    if let Some(data) = data.as_object_mut() {
        data.insert("role".into(), json!(role.name()));
    }
    error
}
