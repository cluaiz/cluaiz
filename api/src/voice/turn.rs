//! Endpoint policy driven by detector scores. No language or model selection here.
#[derive(Clone, Copy)]
pub struct Settings {
    pub on: f32,
    pub off: f32,
    pub complete: f32,
    pub interrupt: f32,
    pub min_ms: u32,
    pub quiet_ms: u32,
    pub wait_ms: u32,
    pub interrupt_ms: u32,
}
#[derive(Debug, PartialEq)]
pub enum Decision {
    Listen,
    Start,
    Interrupt,
    Check(u64),
    Commit,
    Clarify,
}
pub struct Endpoint {
    settings: Settings,
    active: bool,
    voiced: u32,
    quiet: u32,
    revision: u64,
    pending: bool,
    checked: bool,
    playing: bool,
}
const MS: u32 = (super::frames::FRAME * 1000 / super::frames::RATE) as u32;
impl Endpoint {
    pub fn new(s: Settings) -> Option<Self> {
        if [s.on, s.off, s.complete, s.interrupt]
            .iter()
            .any(|v| !(0.0..=1.0).contains(v))
            || s.off >= s.on
            || s.quiet_ms.div_ceil(MS) >= s.wait_ms.div_ceil(MS)
            || [s.min_ms, s.quiet_ms, s.wait_ms, s.interrupt_ms]
                .iter()
                .any(|v| !(1..=60000).contains(v))
        {
            return None;
        }
        Some(Self {
            settings: s,
            active: false,
            voiced: 0,
            quiet: 0,
            revision: 0,
            pending: false,
            checked: false,
            playing: false,
        })
    }
    pub fn reset(&mut self) {
        self.active = false;
        self.voiced = 0;
        self.quiet = 0;
        self.pending = false;
        self.checked = false;
        self.revision += 1;
    }
    /// One calibrated speech probability per frame. Echo suppression is upstream.
    pub fn frame(&mut self, score: f32, playing: bool) -> Option<Decision> {
        if !(0.0..=1.0).contains(&score) {
            return None;
        }
        if self.playing != playing {
            self.voiced = 0;
            self.playing = playing;
        }
        let s = self.settings;
        if !self.active {
            let (threshold, min) = if playing {
                (s.interrupt, s.interrupt_ms)
            } else {
                (s.on, s.min_ms)
            };
            self.voiced = if score >= threshold {
                self.voiced.saturating_add(MS)
            } else {
                0
            };
            if self.voiced >= min {
                self.active = true;
                return Some(if playing {
                    Decision::Interrupt
                } else {
                    Decision::Start
                });
            }
        } else if score > s.off {
            if self.quiet > 0 {
                self.revision += 1;
            }
            self.quiet = 0;
            self.pending = false;
            self.checked = false;
        } else {
            self.quiet += MS;
            if self.quiet >= s.wait_ms {
                self.reset();
                return Some(Decision::Clarify);
            }
            if self.quiet >= s.quiet_ms && !self.checked {
                self.pending = true;
                self.checked = true;
                return Some(Decision::Check(self.revision));
            }
        }
        Some(Decision::Listen)
    }
    pub fn result(&mut self, revision: u64, probability: f32) -> Option<Decision> {
        if !self.pending || revision != self.revision || !(0.0..=1.0).contains(&probability) {
            return None;
        }
        self.pending = false;
        self.revision += 1;
        if probability > self.settings.complete {
            self.reset();
            Some(Decision::Commit)
        } else {
            Some(Decision::Listen)
        }
    }
}
