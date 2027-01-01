//! What an automation may use (docs/automation/permissions.md): the patterns of `permissions`, read the
//! same way when an automation is saved and when each step runs.

use serde_json::{json, Map, Value};

pub const SCOPE_ORDER: [&str; 3] = ["read", "write", "exec"];

/// Methods an automation never calls: an automation does not change its own rules, make keys or invitations or run programs
pub const NOT_CALLABLE: [&str; 12] = [
    "automations.save",
    "automations.draft",
    "automations.fix",
    "automations.delete",
    "automations.enable",
    "automations.disable",
    "tokens.*",
    "invites.*",
    "system.exec",
    "config.set",
    "approvals.approve",
    "approvals.reject",
];

/// The Engine routes a `call` step can name (docs/automation/steps/call.md)
pub const ROUTES: [&str; 4] = ["ingest", "embeddings", "speech", "transcription"];
/// The routes that change nothing: scope `read`, and they run in a dry run. Each one reads its
/// input and gives back an answer (text, vectors, audio); none writes a file or a setting.
pub const READING_ROUTES: [&str; 4] = ROUTES;

fn list<'a>(permissions: &'a Value, field: &str) -> impl Iterator<Item = &'a str> {
    permissions.get(field).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
}

/// `*` matches all; `prefix*` matches what starts with `prefix` (`mcp:github/*`, `fs.*`, `myapi/*`)
pub fn pattern_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix),
        None => pattern == name,
    }
}

pub fn not_callable(method: &str) -> bool {
    NOT_CALLABLE.iter().any(|p| pattern_matches(p, method))
}

pub fn allows_tool(permissions: &Value, tool: &str) -> bool {
    list(permissions, "tools").any(|p| pattern_matches(p, tool))
}

pub fn allows_method(permissions: &Value, method: &str) -> bool {
    list(permissions, "methods").any(|p| pattern_matches(p, method))
}

/// `model: None` is the default chat model, which needs `*`
pub fn allows_model(permissions: &Value, model: Option<&str>) -> bool {
    list(permissions, "models").any(|p| match model {
        Some(model) => pattern_matches(p, model),
        None => p == "*",
    })
}

/// A scope is granted when it, or a higher one, is listed
pub fn allows_scope(permissions: &Value, scope: &str) -> bool {
    let rank = |s: &str| SCOPE_ORDER.iter().position(|o| *o == s);
    let Some(wanted) = rank(scope) else { return false };
    list(permissions, "scopes").filter_map(rank).any(|granted| granted >= wanted)
}

/// A folder includes everything below it; `~` is the home folder. Paths are compared as given
/// (the Engine checks the resolved path again when the step runs).
pub fn allows_folder(permissions: &Value, path: &str) -> bool {
    let wanted = normal(path);
    list(permissions, "folders").any(|folder| {
        let folder = normal(folder);
        wanted == folder || wanted.starts_with(&format!("{}/", folder.trim_end_matches('/')))
    })
}

/// `*.example.com` matches its sub-domains, not `example.com` itself, as `http_fetch` reads it
pub fn allows_host(permissions: &Value, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    names_host(permissions, &host) || list(permissions, "network").map(str::to_ascii_lowercase)
        .any(|pattern| pattern.strip_prefix("*.").is_some_and(|domain| host.ends_with(&format!(".{domain}"))))
}

/// Is this very host written in `permissions.network`, not only matched by a pattern?
pub fn names_host(permissions: &Value, host: &str) -> bool {
    list(permissions, "network").any(|pattern| pattern.eq_ignore_ascii_case(host))
}

/// May a step's `session` use this existing chat? Only a plain chat (kind `chat`, or a chat
/// logged before kinds existed) at the top level: never a run, an agent's session or the
/// automation's own session, which have `/` in their id or another kind. And only a chat of the
/// automation's project (`run_project`; `None` is the user's personal chats), or of a project
/// listed in `permissions.projects`. The text is the reason a chat is refused.
pub fn chat_allowed(permissions: &Value, run_project: Option<&str>, id: &str, kind: Option<&str>, project: Option<&str>) -> Result<(), String> {
    if id.contains('/') || kind.is_some_and(|k| k != "chat") {
        return Err(format!("`{id}` is not a chat (its kind: {}); `session` names a chat", kind.unwrap_or("nested")));
    }
    if project == run_project || project.is_some_and(|p| list(permissions, "projects").any(|granted| granted == p)) {
        return Ok(());
    }
    Err(match (project, run_project) {
        (Some(p), _) => format!("the chat `{id}` belongs to the project `{p}`; add it to the automation's permissions.projects to use it"),
        (None, Some(own)) => format!("the chat `{id}` is a personal chat, and this automation belongs to the project `{own}`"),
        (None, None) => unreachable!("same project"),
    })
}

/// The host of an http(s) URL, without user, port or path
pub fn url_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?;
    let end = if host.starts_with('[') { host.find(']')? + 1 } else { host.find(':').unwrap_or(host.len()) };
    Some(&host[..end]).filter(|h| !h.is_empty())
}

fn normal(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_string()
}

const LIST_FIELDS: [&str; 8] = ["tools", "methods", "folders", "network", "models", "scopes", "projects", "run_from"];

/// Every item of `wanted` is allowed by `granted` (patterns included: `mcp:github/*` covers
/// `mcp:github/*` and `mcp:github/list`)
pub fn covers(granted: &Value, wanted: &Value) -> bool {
    LIST_FIELDS.iter().all(|field| {
        list(wanted, field).all(|item| match *field {
            "projects" | "run_from" => list(granted, field).any(|g| g == item),
            "folders" => allows_folder(granted, item),
            "scopes" => allows_scope(granted, item),
            "network" => list(granted, field).any(|g| g == item) || allows_host(granted, item),
            "models" if item == "*" => allows_model(granted, None),
            _ => list(granted, field).any(|g| pattern_matches(g, item)),
        })
    }) && (wanted.get("outside_content") != Some(&Value::Bool(true)) || granted.get("outside_content") == Some(&Value::Bool(true)))
}

/// Both lists together, each item once
pub fn merge(a: &Value, b: &Value) -> Value {
    let mut out = Map::new();
    for field in LIST_FIELDS {
        let mut items: Vec<String> = Vec::new();
        for item in list(a, field).chain(list(b, field)) {
            add(&mut items, item);
        }
        if !items.is_empty() {
            out.insert(field.into(), json!(items));
        }
    }
    if a.get("outside_content") == Some(&Value::Bool(true)) || b.get("outside_content") == Some(&Value::Bool(true)) {
        out.insert("outside_content".into(), Value::Bool(true));
    }
    Value::Object(out)
}

/// What an automation uses, collected while it is checked
#[derive(Debug, Default, Clone)]
pub struct Needed {
    pub tools: Vec<String>,
    pub methods: Vec<String>,
    pub projects: Vec<String>,
    pub folders: Vec<String>,
    pub network: Vec<String>,
    pub models: Vec<String>,
    pub scopes: Vec<String>,
    pub outside_content: bool,
}

fn add(list: &mut Vec<String>, item: &str) {
    if !list.iter().any(|i| i == item) {
        list.push(item.to_string());
    }
}

impl Needed {
    pub fn tool(&mut self, name: &str) {
        add(&mut self.tools, name);
        self.scope("exec");
    }
    pub fn method(&mut self, name: &str) {
        add(&mut self.methods, name);
    }
    pub fn project(&mut self, id: &str) { add(&mut self.projects, id); }

    pub fn folder(&mut self, path: &str) {
        add(&mut self.folders, path);
    }
    pub fn host(&mut self, host: &str) {
        add(&mut self.network, host);
    }
    pub fn model(&mut self, model: Option<&str>) {
        add(&mut self.models, model.unwrap_or("*"));
    }
    pub fn scope(&mut self, scope: &str) {
        if SCOPE_ORDER.contains(&scope) {
            add(&mut self.scopes, scope);
        }
    }

    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        let mut put = |field: &str, items: &[String]| {
            if !items.is_empty() {
                map.insert(field.into(), json!(items));
            }
        };
        let mut scopes = self.scopes.clone();
        scopes.sort_by_key(|s| SCOPE_ORDER.iter().position(|o| o == s));
        put("tools", &self.tools);
        put("methods", &self.methods);
        put("projects", &self.projects);
        put("folders", &self.folders);
        put("network", &self.network);
        put("models", &self.models);
        put("scopes", &scopes);
        if self.outside_content {
            map.insert("outside_content".into(), Value::Bool(true));
        }
        Value::Object(map)
    }

    /// What the automation uses that `permissions` does not grant; `None` when all is granted
    pub fn missing(&self, permissions: &Value) -> Option<Needed> {
        let missing = Needed {
            tools: self.tools.iter().filter(|t| !allows_tool(permissions, t)).cloned().collect(),
            projects: self.projects.iter().filter(|id| !list(permissions, "projects").any(|p| p == id.as_str())).cloned().collect(),
            methods: self.methods.iter().filter(|m| !allows_method(permissions, m)).cloned().collect(),
            folders: self.folders.iter().filter(|f| !allows_folder(permissions, f)).cloned().collect(),
            network: self.network.iter().filter(|h| !allows_host(permissions, h)).cloned().collect(),
            models: self.models.iter().filter(|m| !allows_model(permissions, if *m == "*" { None } else { Some(m) })).cloned().collect(),
            scopes: self.scopes.iter().filter(|s| !allows_scope(permissions, s)).cloned().collect(),
            outside_content: self.outside_content && permissions.get("outside_content") != Some(&Value::Bool(true)),
        };
        let empty = missing.projects.is_empty() && missing.tools.is_empty() && missing.methods.is_empty() && missing.folders.is_empty() && missing.network.is_empty() && missing.models.is_empty() && missing.scopes.is_empty() && !missing.outside_content;
        (!empty).then_some(missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let p = json!({ "tools": ["mcp:github/*"], "methods": ["fs.*", "notes.create"], "models": ["myapi/*"], "scopes": ["write"], "folders": ["~/Notes"] });
        assert!(allows_tool(&p, "mcp:github/create_issue"));
        assert!(!allows_tool(&p, "mcp:gitlab/x"));
        assert!(allows_method(&p, "fs.read") && allows_method(&p, "notes.create") && !allows_method(&p, "notes.delete"));
        assert!(allows_model(&p, Some("myapi/llama")) && !allows_model(&p, None));
        assert!(allows_scope(&p, "read") && allows_scope(&p, "write") && !allows_scope(&p, "exec"));
        assert!(allows_folder(&p, "~/Notes/a.md") && allows_folder(&p, "~/Notes") && !allows_folder(&p, "~/NotesOld/a"));
        assert!(not_callable("tokens.create") && not_callable("invites.create") && not_callable("automations.save") && !not_callable("automations.run"));
    }

    #[test]
    fn a_step_uses_only_plain_chats_of_its_own_project() {
        let none = json!({});
        assert!(chat_allowed(&none, None, "s_1", Some("chat"), None).is_ok());
        assert!(chat_allowed(&none, None, "s_1", None, None).is_ok(), "a chat logged before kinds");
        assert!(chat_allowed(&none, Some("p1"), "s_1", Some("chat"), Some("p1")).is_ok());
        for (id, kind) in [("auto_k_x/runs/run_1", Some("run")), ("auto_k_x/runs/run_1", None), ("s_1/agents/helper", Some("agent")), ("s_2", Some("agent")), ("auto_k_x", Some("automation"))] {
            assert!(chat_allowed(&none, None, id, kind, None).is_err(), "{id} {kind:?}");
        }
        assert!(chat_allowed(&none, Some("p1"), "s_1", Some("chat"), Some("p2")).unwrap_err().contains("permissions.projects"));
        assert!(chat_allowed(&none, Some("p1"), "s_1", Some("chat"), None).is_err(), "a personal chat from a project automation");
        assert!(chat_allowed(&none, None, "s_1", Some("chat"), Some("p2")).is_err(), "a project chat from a personal automation");
        assert!(chat_allowed(&json!({ "projects": ["p2"] }), Some("p1"), "s_1", Some("chat"), Some("p2")).is_ok());
    }

    #[test]
    fn hosts() {
        let p = json!({ "network": ["*.example.com", "api.github.com"] });
        assert!(allows_host(&p, "docs.example.com") && allows_host(&p, "API.github.com"));
        assert!(!allows_host(&p, "example.com") && !allows_host(&p, "badexample.com") && !allows_host(&p, "evil.com"));
        assert!(!allows_host(&json!({}), "docs.example.com") && !allows_host(&json!({ "network": ["*"] }), "x.y"));
        assert!(names_host(&p, "API.github.com") && !names_host(&p, "docs.example.com"));
        assert!(covers(&p, &json!({ "network": ["docs.example.com", "*.example.com"] })) && !covers(&p, &json!({ "network": ["evil.com"] })));
        assert_eq!(url_host("https://user@docs.example.com:8443/a.pdf?x=1"), Some("docs.example.com"));
        assert_eq!(url_host("http://[::1]:8080/a"), Some("[::1]"));
        assert_eq!(url_host("ftp://x"), None);
    }

    #[test]
    fn covers_and_merge() {
        let granted = json!({ "tools": ["mcp:github/*"], "scopes": ["exec"], "folders": ["~/a"] });
        assert!(covers(&granted, &json!({ "tools": ["mcp:github/list", "mcp:github/*"], "scopes": ["read"], "folders": ["~/a/b"] })));
        assert!(!covers(&granted, &json!({ "tools": ["*"] })));
        assert!(!covers(&granted, &json!({ "outside_content": true })));
        assert_eq!(merge(&json!({ "tools": ["a"] }), &json!({ "tools": ["a", "b"], "models": ["*"] })), json!({ "tools": ["a", "b"], "models": ["*"] }));
    }

    #[test]
    fn missing_lists_only_what_is_not_granted() {
        let mut needed = Needed::default();
        needed.tool("mcp:github/list");
        needed.method("fs.read");
        needed.scope("read");
        let granted = json!({ "tools": ["mcp:github/*"], "scopes": ["exec"] });
        let missing = needed.missing(&granted).unwrap();
        assert_eq!(missing.to_value(), json!({ "methods": ["fs.read"] }));
        assert!(needed.missing(&json!({ "tools": ["*"], "methods": ["fs.*"], "scopes": ["exec"] })).is_none());
    }

    #[test]
    fn project_grants_and_destination_opt_in_are_exact_and_retained() {
        let wanted=json!({"projects":["destination"],"run_from":["source"]});
        assert!(covers(&wanted,&wanted));
        assert!(!covers(&json!({"projects":["*"],"run_from":["*"]}),&wanted));
        assert_eq!(merge(&wanted,&json!({})),wanted);
        let mut needed=Needed::default();
        needed.project("destination");
        assert_eq!(needed.to_value(),json!({"projects":["destination"]}));
        assert!(needed.missing(&json!({"projects":["destination"]})).is_none());
        assert_eq!(needed.missing(&json!({"projects":["other"]})).unwrap().to_value(),json!({"projects":["destination"]}));
    }
}
