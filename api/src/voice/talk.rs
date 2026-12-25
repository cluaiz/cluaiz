//! When the voice says something by itself between turns, and about what. A word on the running jobs is only
//! about steps they really took since the last one, and the pauses between two grow while the user is silent.
use super::board::short;
use serde_json::Value;
use std::time::Duration;
/// Steps that are remembered until they are told; with more, the oldest are left out
const KEPT: usize = 24;
/// The most one pause grows to, in pauses of the setting
const LONGEST: u32 = 6;

/// One step of a job
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub task: String,
    pub line: String,
}
/// What the running jobs did since the user last heard of it
#[derive(Default)]
pub struct News {
    steps: Vec<Step>,
    /// Words on the jobs since the user last spoke
    told: u32,
    /// The last of them
    pub last: String,
}
impl News {
    /// Takes an event of a job. What a job ended with, or asks for, is told as a report instead
    pub fn event(&mut self, kind: &str, data: &Value) {
        let field = |name: &str| data[name].as_str().unwrap_or_default();
        let task = field("task_id");
        match kind {
            "job.step" => {
                let line = format!("{} (\"{}\"): {} {}", field("agent_name"), field("title"), field("tool"), short(field("text")));
                let step = Step { task: task.to_owned(), line: line.trim_end().to_owned() };
                if !self.steps.contains(&step) {
                    self.steps.push(step);
                }
                let old = self.steps.len().saturating_sub(KEPT);
                self.steps.drain(..old);
            }
            "job.done" | "job.failed" | "job.stopped" | "job.approval" => self.steps.retain(|s| s.task != task),
            _ => {}
        }
    }
    /// The user spoke: the next pause is a short one again
    pub fn heard_user(&mut self) {
        self.told = 0;
    }
    /// The silence before the next word on the jobs. `None`: there is nothing new
    pub fn pause(&self, after: Duration) -> Option<Duration> {
        // One small step alone can wait longer than a few of them
        let little = if self.steps.len() == 1 { 2 } else { 1 };
        (!self.steps.is_empty() && !after.is_zero()).then(|| after * ((1 + self.told) * little).min(LONGEST))
    }
    pub fn take(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.steps)
    }
    /// They were not told after all
    pub fn put_back(&mut self, mut steps: Vec<Step>, open: impl Fn(&str) -> bool) {
        steps.retain(|s| open(&s.task));
        steps.append(&mut self.steps);
        self.steps = steps;
    }
    pub fn told(&mut self, text: &str) {
        self.told += 1;
        self.last = text.to_owned();
    }
}
/// The jobs the steps belong to, each once
pub fn tasks(steps: &[Step]) -> Vec<&str> {
    let mut tasks: Vec<&str> = Vec::new();
    for step in steps {
        if !tasks.contains(&step.task.as_str()) {
            tasks.push(&step.task);
        }
    }
    tasks
}
/// The same words again, apart from signs and case
pub fn same(a: &str, b: &str) -> bool {
    let words = |text: &str| -> String { text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect() };
    words(a) == words(b)
}
