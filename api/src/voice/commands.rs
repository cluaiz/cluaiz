//! The commands of one call (pause, resume, interrupt), numbered by its client. A repeated command
//! gets its first answer. A refused one uses its number too, so the client can go on counting.
use super::refusal::conflict;
use cluaiz_cep::CepError;
use serde_json::{json, Value};
use std::collections::VecDeque;
/// Answers kept for repeats; a client repeats its last command, not an old one
const KEPT: usize = 128;
type Answer = Result<Value, CepError>;
/// The method and the digest of its parameters
type Asked = (&'static str, [u8; 32]);
struct Entry {
    cmd: u64,
    key: String,
    asked: Asked,
    answer: Answer,
}
#[derive(Default)]
pub struct Commands {
    log: VecDeque<Entry>,
}
impl Commands {
    pub fn expected(&self) -> u64 {
        self.log.back().map_or(1, |e| e.cmd + 1)
    }
    /// `Err` holds the reply of a command that must not run: the first answer of a repeated one, or
    /// a refusal that names `expected_cmd`.
    pub fn admit(&self, cmd: u64, key: &str, asked: Asked) -> Result<(), Answer> {
        let used = self.log.iter().find(|e| e.cmd == cmd || e.key == key);
        let (reason, message) = match used {
            Some(e) if e.cmd == cmd && e.key == key && e.asked == asked => {
                return Err(e.answer.clone())
            }
            Some(_) => ("request_conflict", "Command number or request ID already used"),
            None if cmd != self.expected() => ("cmd_out_of_order", "Not the next command number"),
            None => return Ok(()),
        };
        let expected = json!({ "expected_cmd": self.expected() });
        Err(Err(conflict(reason, message, expected)))
    }
    /// Keeps the answer, a refusal as well, and passes it on.
    pub fn answered(&mut self, cmd: u64, key: &str, asked: Asked, answer: Answer) -> Answer {
        if self.log.len() >= KEPT {
            self.log.pop_front();
        }
        let (key, kept) = (key.to_owned(), answer.clone());
        self.log.push_back(Entry { cmd, key, asked, answer: kept });
        answer
    }
}
