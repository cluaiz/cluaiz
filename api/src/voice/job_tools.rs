//! The functions only a background job has: a draft of an automation, saving it, and making an agent.
//! Here is what the model reads and writes; `cep/methods/voice/making.rs` runs them through the CEP
//! methods, which hold every rule.
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Map, Value};

pub const DRAFT: &str = "draft_automation";
pub const SAVE: &str = "save_automation";
pub const AGENT: &str = "create_agent";

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// What it should do, or what to change in `flow`: the user's own words with every detail
    pub request: Option<String>,
    /// The automation itself, as an object. Alone it is checked
    #[schemars(with = "Option<Map<String, Value>>")]
    pub flow: Option<Value>,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Save {
    /// The `draft` that draft_automation gave
    pub draft: String,
}
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    /// A new name: letters, digits, _ or -
    pub name: String,
    /// What it does, in one line
    pub description: String,
    /// Its system prompt: who it is, what it does and how it answers
    pub instructions: String,
}

fn function<P: JsonSchema>(name: &str, description: &str) -> Value {
    let mut parameters = serde_json::to_value(schemars::schema_for!(P)).unwrap_or_default();
    if let Some(schema) = parameters.as_object_mut() {
        schema.remove("$schema");
        schema.remove("title");
    }
    json!({"type":"function","function":{"name":name,"description":description,"parameters":parameters}})
}
/// The definitions the model gets. `allowed` tells whether the caller may use a CEP method; `flow` is the
/// schema of an automation, when the model writes it itself
pub fn schemas(allowed: impl Fn(&str) -> bool, flow: Option<Value>) -> Vec<Value> {
    let mut list = Vec::new();
    if ["automations.draft", "automations.validate", "automations.nodes"].iter().all(|m| allowed(m)) {
        let mut draft = function::<Draft>(
            DRAFT,
            "Write or check an automation: steps that run by hand, on a schedule or on an event. It answers with a `draft` id, or with what to correct. Nothing is saved yet.",
        );
        if let Some(flow) = flow {
            draft["function"]["parameters"]["properties"]["flow"] = flow;
        }
        list.push(draft);
        if allowed("automations.save") {
            list.push(function::<Save>(
                SAVE,
                "Save the automation of a `draft` id. The user sees the whole text and confirms. Its triggers stay off.",
            ));
        }
    }
    if ["agents.get", "agents.set"].iter().all(|m| allowed(m)) {
        list.push(function::<Agent>(AGENT, "Make a new agent in this chat, with its own conversation. Only when the user asks for one."));
    }
    list
}
/// What the user is asked for before a call, in the chat's approval mode
pub fn asks(function: &str, mode: &str) -> Option<&'static str> {
    match function {
        SAVE if mode != "full_access" => Some("automation:save"),
        AGENT if mode == "strict" => Some("agent:create"),
        _ => None,
    }
}
/// The arguments of a call, or what the model must correct
pub fn arguments<T: DeserializeOwned>(function: &str, given: Value) -> Result<T, String> {
    serde_json::from_value(given).map_err(|e| failed(&format!("{function}: {e}"), json!({})))
}
/// An answer that tells the model nothing was done
pub fn failed(message: &str, more: Value) -> String {
    let mut answer = json!({"done": false, "error": message});
    if let (Some(answer), Value::Object(more)) = (answer.as_object_mut(), more) {
        answer.extend(more);
    }
    answer.to_string()
}
/// The text without the code fence models like to put around it
pub fn unfenced(text: &str) -> &str {
    let text = text.trim();
    let Some(inner) = text.strip_prefix("```").and_then(|t| t.strip_suffix("```")) else {
        return text;
    };
    inner.split_once('\n').map_or(inner, |(_, body)| body).trim()
}
pub fn format(flow: &str) -> &'static str {
    if flow.starts_with('{') { "json" } else { "yaml" }
}
/// The text of an automation the model gave: an object as YAML, a text as it is
pub fn text_of(flow: &Value) -> String {
    match flow {
        Value::String(text) => unfenced(text).to_owned(),
        object => serde_yaml::to_string(object).unwrap_or_default(),
    }
}
/// One right piece for the place of a problem
pub fn example(path: &str) -> Value {
    match path.split('/').nth(1) {
        Some("on") => json!({"on":[{"schedule":"0 9 * * *"}]}),
        Some("name") => json!({"name":"morning-note"}),
        _ => json!({"steps":[{"id":"write","call":"fs.write","with":{"path":"~/Notes/today.txt","text":"Hello"}}]}),
    }
}
/// The words around the place where a text could not be read (`line 1 column 92`)
pub fn near(text: &str, problem: &str) -> Option<String> {
    let number = |word: &str| problem.rsplit_once(word)?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok();
    let line: Vec<char> = text.lines().nth(number("line ")?.checked_sub(1)?)?.chars().collect();
    let at = number("column ")?.min(line.len());
    Some(line[at.saturating_sub(30)..(at + 20).min(line.len())].iter().collect())
}
/// The errors of a report: where, what, the words around it, and the value that would be right when it is known
pub fn problems(report: &Value) -> Vec<Value> {
    let all = report["problems"].as_array().into_iter().flatten();
    all.filter(|p| p["severity"] == "error")
        .map(|p| {
            let mut out = json!({"path": p["path"], "problem": p["message"]});
            for (from, to) in [("line", "line"), ("near", "near"), ("fix", "use")] {
                if let Some(value) = p.get(from).filter(|v| !v.is_null()) {
                    out[to] = value.clone();
                }
            }
            out
        })
        .collect()
}
/// The same permissions; the order in a list says nothing, and an empty list grants nothing
pub fn same_permissions(a: &Value, b: &Value) -> bool {
    fn sorted(v: &Value) -> Map<String, Value> {
        let fields = v.as_object().into_iter().flatten();
        let mut out = Map::new();
        for (name, value) in fields {
            let value = match value {
                Value::Array(items) if items.is_empty() => continue,
                Value::Null | Value::Bool(false) => continue,
                Value::Array(items) => {
                    let mut items: Vec<String> = items.iter().map(Value::to_string).collect();
                    items.sort();
                    items.dedup();
                    json!(items)
                }
                other => other.clone(),
            };
            out.insert(name.clone(), value);
        }
        out
    }
    sorted(a) == sorted(b)
}
