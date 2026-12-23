//! A website for tests: a function from the request to the answer.
use super::{crawl, read, Http, Value};
use serde_json::json;

pub struct Fake<F: FnMut(&Value) -> Value> {
    answer: F,
    pub calls: Vec<String>,
}

impl<F: FnMut(&Value) -> Value> Fake<F> {
    pub fn new(answer: F) -> Self {
        Self { answer, calls: Vec::new() }
    }
}

impl<F: FnMut(&Value) -> Value> Http for Fake<F> {
    fn fetch(&mut self, request: &Value) -> Value {
        self.calls.push(request["url"].as_str().unwrap_or("").to_owned());
        (self.answer)(request)
    }
}

/// The answer; wrong input, which never reaches the network, is marked `invalid`
fn told(result: Result<Value, String>) -> Value {
    result.unwrap_or_else(|message| json!({ "status": "error", "invalid": true, "message": message }))
}

/// `web.crawl` with a JSON input on a pretended website
pub fn handle(input: &[u8], http: &mut dyn Http) -> Value {
    let args = serde_json::from_slice(input).unwrap();
    told(super::answer(http, |http| crawl::run(http, &args)))
}

/// `web.read` with a JSON input on a pretended website
pub fn handle_read(input: &[u8], http: &mut dyn Http) -> Value {
    let args = serde_json::from_slice(input).unwrap();
    told(super::answer(http, |http| read::run(http, &args)))
}
