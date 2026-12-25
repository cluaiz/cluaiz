//! What the user said in turns that were stopped before the chat had it. The user talks on after a short
//! pause: the new turn then holds the words of both, so nothing is lost by an early interrupt.
use super::frames::RATE;
/// The most sound of stopped turns that is kept, in samples
const KEPT: usize = 60 * RATE;

#[derive(Default)]
pub struct Unsaid {
    /// The sound of the current turn, until its words are known
    heard: Vec<i16>,
    /// The sound of stopped turns
    unheard: Vec<i16>,
    /// The words of the current turn, until the chat takes them
    asked: Option<String>,
    /// The words of stopped turns
    waiting: Vec<String>,
    /// Counts `forget`: words from before it are not put back
    forgotten: u32,
}
/// The question of a turn, as the chat gets it
pub struct Question {
    pub text: String,
    forgotten: u32,
}
impl Unsaid {
    /// The sound of a new turn, after the sound of the turns that were stopped
    pub fn hear(&mut self, samples: Vec<i16>) -> Vec<i16> {
        let mut all = std::mem::take(&mut self.unheard);
        all.extend(samples);
        let old = all.len().saturating_sub(KEPT);
        all.drain(..old);
        self.heard = all.clone();
        all
    }
    /// The sound that `hear` will put before a new turn
    pub fn before(&self) -> &[i16] {
        &self.unheard
    }
    /// The words of the current turn are known
    pub fn said(&mut self, text: &str) {
        self.heard.clear();
        self.asked = Some(text.to_owned());
    }
    /// The current turn failed or had no clear words: the user was told
    pub fn over(&mut self) {
        self.heard.clear();
        self.asked = None;
    }
    /// The user talks on: the next turn gets what this one had
    pub fn stopped(&mut self) {
        // It holds the sound of the turns before it too
        if !self.heard.is_empty() {
            self.unheard = std::mem::take(&mut self.heard);
        }
        self.waiting.extend(self.asked.take());
    }
    /// Words of stopped turns wait for an answer
    pub fn waits(&self) -> bool {
        !self.waiting.is_empty()
    }
    /// The user stopped the call or the turn by hand
    pub fn forget(&mut self) {
        let forgotten = self.forgotten + 1;
        *self = Self { forgotten, ..Self::default() };
    }
    /// The chat takes the words of this turn, after those of the stopped ones
    pub fn take(&mut self) -> Question {
        self.waiting.extend(self.asked.take());
        let text = std::mem::take(&mut self.waiting).join(" ");
        Question { text, forgotten: self.forgotten }
    }
    /// The turn was stopped before the chat wrote the question down
    pub fn put_back(&mut self, question: Question) {
        if question.forgotten == self.forgotten {
            self.waiting.insert(0, question.text);
        }
    }
}
