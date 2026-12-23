//! Calling a project's saved APIs from a chat with the Engine's own `http_request`, when the plugin
//! of that function is not installed. It reaches only what the user saved: the address, methods and
//! sign-in of one of these APIs. The approval rule and the network checks are those of
//! `plugins::http`.

use serde_json::{json, Value};

use super::sources::{Api, Sources};

/// The function a model calls, named as the plugin's so that an API is described one way
pub const CALL_API: &str = "http_request";

/// Most bytes of an answer a model may ask for: about 8,000 tokens
const MAX_ANSWER: u64 = 32 * 1024;

impl Api {
    /// It needs no sign-in, or its key is saved
    fn callable(&self) -> bool {
        self.sign_in == "none" || self.connection().is_some()
    }

    /// `url` is its address, or under it
    fn has(&self, url: &url::Url) -> bool {
        let Ok(base) = url::Url::parse(&self.base) else { return false };
        let rest = url.path().strip_prefix(base.path().trim_end_matches('/'));
        base.origin() == url.origin() && rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

impl Sources {
    fn apis(&self) -> impl Iterator<Item = &Api> {
        self.items.iter().filter_map(|source| source.record.api.as_ref()).filter(|api| api.callable())
    }

    /// The function's schema, when an API can be called
    pub fn call_schema(&self) -> Option<Value> {
        self.apis().next()?;
        let pairs = |about: &str| json!({ "type": "array", "items": { "type": "array", "items": { "type": "string" } }, "description": about });
        Some(json!({ "type": "function", "function": {
            "name": CALL_API,
            "description": cluaiz_core::prompts::text("workspace.call_api"),
            "parameters": { "type": "object", "properties": {
                "url": { "type": "string", "description": "The whole address" },
                "method": { "type": "string", "enum": ["GET", "HEAD", "OPTIONS", "POST", "PUT", "PATCH", "DELETE"], "description": "Default GET" },
                "connection": { "type": "string", "description": "As the API's description gives it" },
                "query": pairs("[name, value] pairs added to the address"),
                "json": { "description": "JSON body of a write" },
                "max_bytes": { "type": "integer", "minimum": 1, "maximum": MAX_ANSWER, "description": "Most bytes of the answer, default 16384. A longer answer is cut" },
                "form": pairs("Form fields of a write, instead of json")
            }, "required": ["url"] }
        } }))
    }

    /// Whether `input` calls one of the saved APIs as it was saved. Err tells the model what is wrong
    pub fn may_call(&self, input: &Value) -> Result<(), String> {
        let url = input["url"].as_str().and_then(|url| url::Url::parse(url).ok()).ok_or("\"url\" is not a whole address")?;
        if input["max_bytes"].as_u64().is_some_and(|bytes| bytes > MAX_ANSWER) {
            return Err(format!("max_bytes is at most {MAX_ANSWER}"));
        }
        let method = input["method"].as_str().unwrap_or("GET");
        let mut wrong = "this address is not of an API saved in the project".to_string();
        for api in self.apis().filter(|api| api.has(&url)) {
            if !api.methods.iter().any(|allowed| allowed.eq_ignore_ascii_case(method)) {
                wrong = format!("{method} is not allowed for this API");
            } else if input["connection"].as_str() != api.connection() {
                wrong = "send \"connection\" exactly as read_item gives it for this API".into();
            } else {
                return Ok(());
            }
        }
        Err(wrong)
    }
}

#[cfg(test)]
#[path = "test_source_call.rs"]
mod tests;
