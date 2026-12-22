//! One ordered stream per turn. Queue pressure never drops a middle chunk.
use super::session::{Session, Turn};
use std::collections::VecDeque;

#[derive(Debug, PartialEq)]
pub enum Error {
    Stale,
    Invalid,
    Full,
    OutOfOrder,
}
struct Part {
    id: u64,
    pcm: Vec<i16>,
    last: bool,
}
pub struct Playback {
    turn: Turn,
    rate: u32,
    next: u64,
    queue: VecDeque<Part>,
    buffered: usize,
    heard: usize,
    previous: Option<(u64, usize)>,
    sealed: bool,
}
impl Playback {
    pub fn new(s: &Session, t: &Turn, rate: u32) -> Result<Self, Error> {
        if !s.accepts(t) {
            return Err(Error::Stale);
        }
        if !(4..=384000).contains(&rate) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            turn: t.clone(),
            rate,
            next: 1,
            queue: VecDeque::new(),
            buffered: 0,
            heard: 0,
            previous: None,
            sealed: false,
        })
    }
    pub fn enqueue(&mut self, s: &Session, pcm: &[i16], last: bool) -> Result<u64, Error> {
        if !s.accepts(&self.turn) {
            return Err(Error::Stale);
        }
        if self.sealed || pcm.is_empty() || pcm.len() > self.rate as usize / 4 {
            return Err(Error::Invalid);
        }
        if self.buffered + pcm.len() > 2 * self.rate as usize || self.queue.len() >= 256 {
            return Err(Error::Full);
        }
        let id = self.next;
        self.queue.push_back(Part {
            id,
            pcm: pcm.to_vec(),
            last,
        });
        self.next += 1;
        self.buffered += pcm.len();
        self.sealed = last;
        Ok(id)
    }
    pub fn pending<'a>(
        &'a self,
        s: &Session,
        after: u64,
    ) -> impl Iterator<Item = (u64, &'a [i16], bool)> + 'a {
        let live = s.accepts(&self.turn);
        self.queue
            .iter()
            .filter(move |p| live && !self.turn.cancelled() && p.id > after)
            .map(|p| (p.id, p.pcm.as_slice(), p.last))
    }
    /// Return true only on the final fully played part.
    pub fn played(
        &mut self,
        s: &mut Session,
        generation: u64,
        id: u64,
        samples: usize,
        complete: bool,
    ) -> Result<bool, Error> {
        if !s.accepts(&self.turn) || self.turn.generation != generation {
            return Err(Error::Stale);
        }
        if complete && self.previous == Some((id, samples)) {
            return Ok(self.sealed && self.queue.is_empty());
        }
        let head = self.queue.front().ok_or(Error::OutOfOrder)?;
        if head.id != id {
            return Err(Error::OutOfOrder);
        }
        if samples == 0
            || samples < self.heard
            || samples > head.pcm.len()
            || complete != (samples == head.pcm.len())
        {
            return Err(Error::Invalid);
        }
        s.playback_started(&self.turn);
        self.heard = samples;
        let done = complete && head.last;
        if complete {
            self.previous = Some((id, samples));
            self.buffered -= samples;
            self.heard = 0;
            self.queue.pop_front();
        }
        Ok(done)
    }
}
