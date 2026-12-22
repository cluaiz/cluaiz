//! Refusals a client can act on: a stable reason, and the value the Engine expected instead.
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
