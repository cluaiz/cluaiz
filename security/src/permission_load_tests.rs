//! `PermissionSchema::load_from` with a file that does not fit the schema: what stays of the login switch,
//! and what the log says. The keys here are made up.
use super::PermissionSchema;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const KEYS: [&str; 2] = ["sk-cluaiz-11112222333344445555666677778888", "sk-cluaiz-9999aaaabbbbccccddddeeeeffff0000"];

/// A folder of its own with a `permission.json`
struct Home(PathBuf);

impl Home {
    fn with(text: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cluaiz-perm-load-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("permission.json"), text).unwrap();
        Self(dir)
    }

    fn of(file: Value) -> Self {
        Self::with(&serde_json::to_string_pretty(&file).unwrap())
    }

    fn load(&self) -> PermissionSchema {
        PermissionSchema::load_from(&self.0.join("permission.json"))
    }

    fn kept(&self) -> String {
        std::fs::read_to_string(self.0.join("permission.json.broken")).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Every field of every event, as text
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl tracing::field::Visit for Log {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.lock().unwrap().push_str(&format!("{}={value:?}\n", field.name()));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut self.clone());
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn logged(home: &Home) -> String {
    let log = Log::default();
    tracing::subscriber::with_default(log.clone(), || home.load());
    let text = log.0.lock().unwrap().clone();
    text
}

fn with_text_keys(required: bool) -> Value {
    json!({ "api_port": 9000, "stream_telemetry": true, "api_auth": { "required": required, "tokens": KEYS } })
}

#[test]
fn login_stays_required_when_the_keys_cannot_be_read() {
    let home = Home::of(with_text_keys(true));
    let schema = home.load();
    assert!(schema.api_auth.required);
    assert!(schema.api_auth.tokens.is_empty());
    // Every other setting is the default, and the file is kept
    let default = PermissionSchema::default();
    assert_eq!((schema.api_port, schema.stream_telemetry), (default.api_port, default.stream_telemetry));
    assert!(home.kept().contains(KEYS[1]));
}

#[test]
fn login_that_was_off_or_not_named_stays_off() {
    let wrong = |auth: Value| json!({ "api_port": "nine", "api_auth": auth });
    let files = [with_text_keys(false), wrong(json!({})), wrong(json!({ "required": "yes" })), wrong(json!([])), json!({ "api_port": "nine" }), json!([true])];
    for file in files {
        assert!(!Home::of(file.clone()).load().api_auth.required, "{file}");
    }
    // Not JSON at all: it cannot say what it was
    assert!(!Home::with("{ \"api_auth\": { \"required\": true, \"tok").load().api_auth.required);
}

#[test]
fn login_stays_required_when_another_field_has_the_wrong_type() {
    let key = json!({ "name": "ci", "token": KEYS[0] });
    for (field, value) in [("api_port", json!("nine")), ("active_slots", json!([])), ("exec", json!(true))] {
        let mut file = json!({ "api_auth": { "required": true, "tokens": [key] } });
        file[field] = value;
        assert!(Home::of(file).load().api_auth.required, "{field}");
    }
}

#[test]
fn login_stays_required_at_the_next_start_and_after_a_save() {
    let home = Home::of(with_text_keys(true));
    assert!(home.load().api_auth.required);
    let mut schema = home.load();
    assert!(schema.api_auth.required, "second start");
    schema.merge_patch(&json!({ "model_header_info": true })).unwrap();
    schema.save_to(&home.0.join("permission.json")).unwrap();
    let schema = home.load();
    assert!(schema.api_auth.required && schema.model_header_info, "start after a save");
    assert!(home.kept().contains(KEYS[0]), "the kept copy is still the old file");
    // Off by the owner's own choice
    let mut schema = home.load();
    schema.merge_patch(&json!({ "api_auth": { "required": false } })).unwrap();
    schema.save_to(&home.0.join("permission.json")).unwrap();
    assert!(!home.load().api_auth.required);
}

/// In a process of its own: `tracing` remembers for each log line whether somebody listens, and a test
/// beside this one may reach the line first
#[test]
fn the_log_names_the_place_and_never_a_value_of_the_file() {
    const NAME: &str = "permission_schema::load_tests::the_log_names_the_place_and_never_a_value_of_the_file";
    const CHILD: &str = "CLUAIZ_TEST_LOG_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let reply = std::process::Command::new(std::env::current_exe().unwrap()).args([NAME, "--exact", "--nocapture"]).env(CHILD, "1").output().unwrap();
        let text = String::from_utf8_lossy(&reply.stdout);
        assert!(reply.status.success() && text.contains("1 passed"), "{text} {}", String::from_utf8_lossy(&reply.stderr));
        return;
    }
    let secret = KEYS[0];
    let files = [
        with_text_keys(true).to_string(),
        json!({ "api_port": secret }).to_string(),
        json!({ "api_auth": { "tokens": [{ "name": "ci", "token": secret, (secret): 1 }] } }).to_string(),
        json!({ "api_auth": secret }).to_string(),
        format!("{{ \"api_auth\": {{ \"tokens\": [\"{secret}\" \"{secret}\"] }} }}"),
        format!("{{ \"api_auth\": {{ \"tokens\": [\"{secret}"),
    ];
    for file in files {
        let log = logged(&Home::with(&file));
        assert!(log.contains("permission.json is not valid") && log.contains("line 1 column"), "{log}");
        assert!(!log.contains("sk-cluaiz") && !log.contains(&secret[10..]), "a key is in the log");
    }
}
