//! Reads the stream of a background job's chat turn: the text, the steps, a question for the user, and at
//! the end the result of the job, which is what the agent wrote after its last step.
use super::board::short;
use cluaiz_cep::CepError;
use serde_json::Value;

/// What one chunk of the stream says
#[derive(Debug, PartialEq)]
pub enum Seen {
    Nothing,
    Wrote(String),
    Step { tool: String, text: String },
    /// The `permission_request`: the step waits for the user
    Asks(Value),
    /// The step runs, so what it asked for was allowed
    Runs,
    /// The step is over; `why` tells what the user said to a refused one
    Over { status: &'static str, why: Option<String> },
}
#[derive(Default)]
pub struct Reading {
    /// The text after the last step
    answer: String,
    whole: String,
    /// The type of the error that ended the turn
    failed: Option<String>,
    /// The answer reached its token limit
    cut: bool,
    /// It called something that does work. Finding, loading and reading what the Engine keeps does none
    used: bool,
}
impl Reading {
    pub fn read(&mut self, chunk: &Value) -> Seen {
        if let Some(error) = chunk.get("error").filter(|e| !e.is_null()) {
            let kind = error["code"].as_str().or(error["type"].as_str());
            self.failed = Some(kind.unwrap_or("worker_failed").to_owned());
            return Seen::Nothing;
        }
        let choice = &chunk["choices"][0];
        self.cut |= choice["finish_reason"] == "length";
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.answer.push_str(text);
            self.whole.push_str(text);
            return Seen::Wrote(text.to_owned());
        }
        if let Some(call) = delta["tool_calls"].get(0) {
            self.answer.clear();
            self.used |= call["type"] != "tools";
            let f = &call["function"];
            let tool = f["name"].as_str().unwrap_or("tool").to_owned();
            return Seen::Step { tool, text: about(f) };
        }
        if let Some(ask) = delta.get("permission_request") {
            return Seen::Asks(ask.clone());
        }
        if delta["tool_status"]["status"] == "running" {
            return Seen::Runs;
        }
        let Some(result) = delta.get("tool_result") else {
            return Seen::Nothing;
        };
        match result["status"].as_str() {
            Some("denied") => {
                let said = result["output_result"]["message"].as_str().unwrap_or("Not allowed");
                Seen::Over { status: "denied", why: Some(said.to_owned()) }
            }
            Some("failed") => Seen::Over { status: "failed", why: None },
            _ => Seen::Over { status: "completed", why: None },
        }
    }
    /// Whether the agent has used a tool
    pub fn used(&self) -> bool {
        self.used
    }
    /// The result of the job. One that wrote nothing after its last step gives what it wrote before
    pub fn end(self) -> Result<String, CepError> {
        if let Some(kind) = self.failed {
            return Err(CepError::unavailable(&kind, "The turn of the job failed"));
        }
        let text = [self.answer.trim(), self.whole.trim()].into_iter().find(|t| !t.is_empty());
        let text = text.ok_or_else(|| CepError::unavailable("empty_answer", "The agent gave no answer"))?;
        if self.cut {
            return Ok(format!("{text}\n\n(The text stops here: the limit of one answer was reached.)"));
        }
        Ok(text.to_owned())
    }
}
/// The model has read its prompt: the chunk has something it wrote
pub fn begun(chunk: &Value) -> bool {
    let delta = &chunk["choices"][0]["delta"];
    let text = |name: &str| delta[name].as_str().is_some_and(|t| !t.is_empty());
    text("content") || text("reasoning_content") || delta["tool_calls"].is_array()
}
/// What a step is about: the function of a tool that has several, and the texts it was given
fn about(f: &Value) -> String {
    fn texts(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(list) => list.iter().for_each(|v| texts(v, out)),
            Value::Object(map) => map.values().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let mut out: Vec<String> = f["sub_function"].as_str().map(str::to_owned).into_iter().collect();
    match &f["arguments"] {
        Value::String(raw) => texts(&serde_json::from_str(raw).unwrap_or(Value::Null), &mut out),
        given => texts(given, &mut out),
    }
    short(&out.join(" "))
}
