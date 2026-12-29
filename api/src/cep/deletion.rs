//! How a call deletes: its optional `mode` and what the answer calls the result. The deletion itself is
//! `cluaiz_core::delete`, the one function every method uses.

use cluaiz_cep::CepError;
use cluaiz_core::{DeleteError, DeleteMode};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "DeleteMode")]
pub enum Mode {
    Bin,
    Permanent,
}

impl From<Mode> for DeleteMode {
    fn from(value: Mode) -> Self {
        match value {
            Mode::Bin => Self::Bin,
            Mode::Permanent => Self::Permanent,
        }
    }
}

/// The text of the error `no_bin` in the description of a method
pub const NO_BIN: &str = "`mode` was `bin` and no Recycle Bin or Trash takes it: nothing was deleted";

/// The error of a deletion that did not happen; `kind` is the type of one without a cause of its own
pub fn failure(error: DeleteError, kind: &str) -> CepError {
    match error {
        DeleteError::NoBin(message) => CepError::conflict("no_bin", message),
        DeleteError::Denied(message) => super::roots::io_error("delete", std::io::Error::new(std::io::ErrorKind::PermissionDenied, message)),
        DeleteError::Failed(message) => CepError::unavailable(kind, message),
    }
}
