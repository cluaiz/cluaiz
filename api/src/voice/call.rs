//! One call owns the microphone stream, transcript decision, playback and work receipts.
use super::{
    frames::{self, Capture, Input},
    playback::{self, Playback},
    session::{Owner, Session, Turn},
    work::Work,
};
use cluaiz_cep::TaskStore;
use std::sync::Arc;
pub struct Call {
    session: Session,
    input: Capture,
    output: Option<Playback>,
    work: Work,
    confirmed: bool,
}
pub enum Packet {
    Accepted,
    Replay,
    Transcribe(Turn, Vec<i16>),
}
#[derive(Debug, PartialEq)]
pub enum Transcript<'a> {
    Ignore,
    Caption(&'a str),
    Repeat,
    Chat(&'a str),
}
impl Call {
    pub fn new(owner: Owner, tasks: Arc<TaskStore>) -> Self {
        let session = Session::new(owner);
        Self {
            input: Capture::new(&session),
            output: None,
            work: Work::new(&session, tasks),
            session,
            confirmed: false,
        }
    }
    pub fn session(&self) -> &Session {
        &self.session
    }
    pub fn expected_seq(&self) -> u64 {
        self.input.expected()
    }
    pub fn input(
        &mut self,
        epoch: u64,
        seq: u64,
        pcm: &[u8],
        end: bool,
    ) -> Result<Packet, frames::Error> {
        match self.input.push(&self.session, epoch, seq, pcm, end)? {
            Input::Replay => Ok(Packet::Replay),
            Input::Accepted => Ok(Packet::Accepted),
            Input::Final(samples) => {
                let t = self
                    .session
                    .begin(epoch)
                    .ok_or(frames::Error::NotListening)?;
                self.confirmed = false;
                Ok(Packet::Transcribe(t, samples))
            }
        }
    }
    pub fn transcript<'a>(
        &mut self,
        t: &Turn,
        text: &'a str,
        finalized: bool,
        uncertain: bool,
    ) -> Transcript<'a> {
        if !self.session.accepts(t) || self.confirmed {
            return Transcript::Ignore;
        }
        if !finalized {
            return Transcript::Caption(text);
        }
        if uncertain || text.trim().is_empty() {
            self.session.finish(t);
            return Transcript::Repeat;
        }
        self.confirmed = true;
        Transcript::Chat(text)
    }
    pub fn work_for(&mut self, t: &Turn) -> Option<(&Session, &mut Work)> {
        (self.confirmed && self.session.accepts(t)).then_some((&self.session, &mut self.work))
    }
    pub fn status(&self, id: &str) -> Result<serde_json::Value, cluaiz_cep::CepError> {
        self.work.status(&self.session, id)
    }
    pub fn cancel_work(&self, id: &str) -> Result<serde_json::Value, cluaiz_cep::CepError> {
        self.work.cancel(&self.session, id)
    }
    pub async fn idle(
        &mut self,
        id: &str,
        quiet: bool,
    ) -> Result<Option<serde_json::Value>, cluaiz_cep::CepError> {
        self.work.take_idle(&self.session, id, quiet).await
    }
    /// A turn that starts without the microphone: the Engine has something to tell. `None` when the call
    /// does not listen now. Microphone samples of an utterance that never ended are dropped with it.
    pub fn speak_up(&mut self) -> Option<Turn> {
        let turn = self.session.begin(self.session.epoch())?;
        self.confirmed = true;
        Some(turn)
    }
    /// Packets of an utterance came, and its last one did not
    pub fn hears(&self) -> bool {
        self.input.open(&self.session)
    }
    pub fn start_audio(&mut self, t: &Turn, rate: u32) -> Result<(), playback::Error> {
        if !self.confirmed || self.output.is_some() {
            return Err(playback::Error::Invalid);
        }
        self.output = Some(Playback::new(&self.session, t, rate)?);
        Ok(())
    }
    pub fn queue(&mut self, t: &Turn, pcm: &[i16], last: bool) -> Result<u64, playback::Error> {
        if !self.session.accepts(t) {
            return Err(playback::Error::Stale);
        }
        self.output
            .as_mut()
            .ok_or(playback::Error::Stale)?
            .enqueue(&self.session, pcm, last)
    }
    pub fn output(&self) -> Option<&Playback> {
        self.output.as_ref()
    }
    pub fn played(
        &mut self,
        t: &Turn,
        id: u64,
        count: usize,
        complete: bool,
    ) -> Result<bool, playback::Error> {
        if !self.session.accepts(t) {
            return Err(playback::Error::Stale);
        }
        let done = self.output.as_mut().ok_or(playback::Error::Stale)?.played(
            &mut self.session,
            t.generation,
            id,
            count,
            complete,
        )?;
        if done {
            self.finish(t);
        }
        Ok(done)
    }
    pub fn finish(&mut self, t: &Turn) -> bool {
        if !self.session.finish(t) {
            return false;
        }
        self.output = None;
        self.confirmed = false;
        true
    }
    pub fn interrupt(&mut self, generation: u64) -> bool {
        if !self.session.interrupt(generation) {
            return false;
        }
        self.output = None;
        self.confirmed = false;
        self.session.resume(self.session.epoch())
    }
    pub fn pause(&mut self) -> bool {
        if !self.session.pause() {
            return false;
        }
        self.clear();
        true
    }
    pub fn resume(&mut self, epoch: u64) -> bool {
        self.session.resume(epoch)
    }
    pub fn end(&mut self) {
        self.session.end();
        self.clear();
    }
    fn clear(&mut self) {
        self.confirmed = false;
        self.output = None;
        self.input.reset(&self.session);
    }
}
