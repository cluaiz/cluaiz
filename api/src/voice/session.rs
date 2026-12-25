use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Listening,
    Processing,
    Speaking,
    Interrupted,
    Paused,
    Failed,
    Ended,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub principal: String,
    pub organization: String,
    pub project: Option<String>,
    pub chat: String,
}
#[derive(Clone, Debug)]
pub struct Turn {
    pub number: u64,
    pub generation: u64,
    cancelled: Arc<AtomicBool>,
}
impl Turn {
    /// For work that is made ready before its turn begins, or is dropped
    pub fn ahead() -> Self {
        Self { number: 0, generation: 0, cancelled: Arc::new(AtomicBool::new(false)) }
    }
    pub fn cancellation(&self) -> Arc<AtomicBool> {
        self.cancelled.clone()
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}
pub struct Session {
    pub(super) identity: Arc<()>,
    owner: Owner,
    state: State,
    epoch: u64,
    current: Turn,
}
impl Session {
    pub fn new(owner: Owner) -> Self {
        Self {
            identity: Arc::new(()),
            owner,
            state: State::Listening,
            epoch: 1,
            current: Turn {
                number: 0,
                generation: 0,
                cancelled: Arc::new(AtomicBool::new(false)),
            },
        }
    }
    pub fn owner(&self) -> &Owner {
        &self.owner
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn generation(&self) -> u64 {
        self.current.generation
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn accepts(&self, t: &Turn) -> bool {
        matches!(self.state, State::Processing | State::Speaking)
            && Arc::ptr_eq(&self.current.cancelled, &t.cancelled)
            && self.current.number == t.number
            && self.current.generation == t.generation
            && !t.cancelled()
    }
    fn invalidate(&mut self, next: State) {
        self.current.cancelled.store(true, Ordering::Release);
        self.current.generation += 1;
        self.state = next;
    }
    pub fn begin(&mut self, epoch: u64) -> Option<Turn> {
        if self.state != State::Listening || self.epoch != epoch {
            return None;
        }
        self.invalidate(State::Processing);
        self.current.number += 1;
        self.current.cancelled = Arc::new(AtomicBool::new(false));
        Some(self.current.clone())
    }
    pub fn playback_started(&mut self, t: &Turn) -> bool {
        if !self.accepts(t) {
            return false;
        }
        self.state = State::Speaking;
        true
    }
    pub fn finish(&mut self, t: &Turn) -> bool {
        if !self.accepts(t) {
            return false;
        }
        self.invalidate(State::Listening);
        true
    }
    pub fn interrupt(&mut self, generation: u64) -> bool {
        if generation != self.current.generation || !self.accepts(&self.current) {
            return false;
        }
        self.invalidate(State::Interrupted);
        true
    }
    pub fn pause(&mut self) -> bool {
        if matches!(self.state, State::Ended | State::Paused | State::Failed) {
            return false;
        }
        self.invalidate(State::Paused);
        self.epoch += 1;
        true
    }
    pub fn resume(&mut self, epoch: u64) -> bool {
        if !matches!(self.state, State::Interrupted | State::Paused) || self.epoch != epoch {
            return false;
        }
        self.state = State::Listening;
        true
    }
    pub fn fail(&mut self) {
        if !matches!(self.state, State::Ended | State::Failed) {
            self.invalidate(State::Failed);
        }
    }
    pub fn end(&mut self) {
        if self.state != State::Ended {
            self.invalidate(State::Ended);
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}
