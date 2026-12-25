//! PCM16LE input. A final packet seals the current utterance once.
use super::session::{Session, State};
pub const RATE: usize = 16000;
pub const FRAME: usize = 512;
const MAX_PACKET: usize = 8 * FRAME * 2;
const MAX_SAMPLES: usize = RATE * 60;
#[derive(Debug, PartialEq)]
pub enum Error {
    Stale,
    Gap(u64),
    Conflict,
    Invalid,
    TooLong,
    NotListening,
}
#[derive(Debug, PartialEq)]
pub enum Input {
    Accepted,
    Replay,
    Final(Vec<i16>),
}
pub struct Capture {
    identity: std::sync::Arc<()>,
    generation: u64,
    epoch: u64,
    last: u64,
    previous: Vec<u8>,
    finalized: bool,
    samples: Vec<i16>,
}
impl Capture {
    pub fn new(session: &Session) -> Self {
        Self {
            identity: session.identity.clone(),
            generation: session.generation(),
            epoch: session.epoch(),
            last: 0,
            previous: Vec::new(),
            finalized: false,
            samples: Vec::new(),
        }
    }
    /// The number of the next packet
    pub fn expected(&self) -> u64 {
        self.last + 1
    }
    /// An utterance has begun and not ended
    pub fn open(&self, session: &Session) -> bool {
        self.generation == session.generation() && !self.finalized && !self.samples.is_empty()
    }
    pub fn reset(&mut self, session: &Session) {
        *self = Self::new(session);
    }
    pub fn push(
        &mut self,
        session: &Session,
        epoch: u64,
        seq: u64,
        bytes: &[u8],
        end: bool,
    ) -> Result<Input, Error> {
        if !std::sync::Arc::ptr_eq(&self.identity, &session.identity)
            || matches!(session.state(), State::Failed | State::Ended)
            || self.epoch != epoch
            || epoch != session.epoch()
            || seq == 0
            || seq > 9_007_199_254_740_991
        {
            return Err(Error::Stale);
        }
        if seq == self.last {
            return if bytes == self.previous && end == self.finalized {
                Ok(Input::Replay)
            } else {
                Err(Error::Conflict)
            };
        }
        if session.state() != State::Listening
            || (self.finalized && self.generation == session.generation())
        {
            return Err(Error::NotListening);
        }
        if seq != self.last + 1 {
            return Err(Error::Gap(self.last + 1));
        }
        let retained = if self.generation == session.generation() {
            self.samples.len()
        } else {
            0
        };
        if bytes.len() > MAX_PACKET
            || bytes.len() % 2 != 0
            || (!end && bytes.len() % (2 * FRAME) != 0)
            || (bytes.is_empty() && (!end || retained == 0))
        {
            return Err(Error::Invalid);
        }
        if retained + bytes.len() / 2 > MAX_SAMPLES {
            return Err(Error::TooLong);
        }
        if self.generation != session.generation() {
            self.samples.clear();
            self.generation = session.generation();
        }
        self.samples.extend(
            bytes
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]])),
        );
        self.last = seq;
        self.previous.clear();
        self.previous.extend_from_slice(bytes);
        self.finalized = end;
        if end {
            Ok(Input::Final(std::mem::take(&mut self.samples)))
        } else {
            Ok(Input::Accepted)
        }
    }
}
