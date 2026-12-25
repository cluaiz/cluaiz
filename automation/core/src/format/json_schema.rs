//! The JSON Schema of the automation file (`automations.schema`), made from the same tables the checker reads,
//! so the schema and the checks cannot drift apart.

use super::tables::{self, Field, Ty};
use serde_json::{json, Map, Value};

const NAME: &str = "^[a-z0-9][a-z0-9_-]{0,63}$";

pub fn automation_schema() -> Value {
    let mut defs = Map::new();
    defs.insert("step".into(), step_schema());
    defs.insert("steps".into(), json!({ "type": "array", "items": { "$ref": "#/$defs/step" } }));
    defs.insert("trigger".into(), trigger_schema());
    defs.insert(
        "expression".into(),
        json!({ "description": "true, false, or an object with one operator: { \"gt\": [a, b] } (see automations.nodes for every operator)", "anyOf": [{ "type": "boolean" }, { "type": "object", "minProperties": 1, "maxProperties": 1 }] }),
    );
    let mut schema = object(tables::AUTOMATION, &[]);
    let obj = schema.as_object_mut().map(std::mem::take).unwrap_or_default();
    let mut root = Map::new();
    root.insert("$schema".into(), json!("https://json-schema.org/draft/2020-12/schema"));
    root.insert("title".into(), json!("Cluaiz automation"));
    root.extend(obj);
    if let Some(props) = root.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert("automation".into(), json!({ "const": tables::VERSION, "description": "The format version" }));
        if let Some(name) = props.get_mut("name").and_then(Value::as_object_mut) {
            name.insert("pattern".into(), json!(NAME));
        }
    }
    root.insert("$defs".into(), Value::Object(defs));
    Value::Object(root)
}

/// The same file for the argument of a function a model calls: which kinds of steps and triggers there are and
/// what each one holds, in about 1200 characters. The other fields are left to the checker. A grammar
/// made from it writes the keys in this order.
pub fn short_schema() -> Value {
    let list = |first: Value, kinds: Vec<(&str, &Ty)>, last: Value| {
        let mut keys = first.as_object().cloned().unwrap_or_default();
        keys.extend(kinds.into_iter().map(|(key, ty)| (key.to_owned(), short(ty))));
        keys.extend(last.as_object().cloned().unwrap_or_default());
        json!({ "type": "array", "items": { "type": "object", "properties": keys, "additionalProperties": true } })
    };
    let steps = tables::KINDS.iter().map(|k| (k.key, &k.ty)).collect();
    let on = tables::TRIGGERS.iter().map(|t| (t.key, &t.ty)).collect();
    json!({
        "type": "object",
        "properties": {
            "automation": { "const": tables::VERSION },
            "name": { "type": "string", "pattern": NAME },
            "description": { "type": "string" },
            "on": list(json!({}), on, json!({})),
            "steps": list(json!({ "id": { "type": "string" }, "when": short(&Ty::Expr) }), steps, json!({ "with": {} })),
        },
        "required": ["automation", "name", "description", "steps"],
        "additionalProperties": true,
    })
}
fn short(ty: &Ty) -> Value {
    match ty {
        Ty::Expr => json!({ "type": ["object", "boolean"] }),
        Ty::Object(_) | Ty::Map(_) | Ty::Schema => json!({ "type": "object" }),
        Ty::List(_) | Ty::Triggers => json!({ "type": "array" }),
        Ty::Steps => json!({ "type": "array", "items": { "type": "object" } }),
        Ty::OneOf(options) => json!({ "anyOf": options.iter().map(short).collect::<Vec<_>>() }),
        plain => of(plain),
    }
}

fn object(fields: &[Field], also: &[&Field]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for field in fields.iter().chain(also.iter().copied()) {
        let mut schema = of(&field.ty);
        if let Some(map) = schema.as_object_mut() {
            map.insert("description".into(), json!(field.desc));
        }
        properties.insert(field.name.into(), schema);
        if field.required {
            required.push(json!(field.name));
        }
    }
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

fn of(ty: &Ty) -> Value {
    match ty {
        Ty::Text => json!({ "type": "string" }),
        Ty::Bool => json!({ "type": "boolean" }),
        Ty::Int => json!({ "type": "integer" }),
        Ty::Number => json!({ "type": "number" }),
        Ty::Duration => json!({ "type": "string", "pattern": "^-?([0-9]+(ms|s|m|h|d))+$" }),
        Ty::Size => json!({ "type": "string", "pattern": "^[0-9]+(B|KB|MB|GB)$" }),
        Ty::Time => json!({ "type": "string", "format": "date-time" }),
        Ty::Expr => json!({ "$ref": "#/$defs/expression" }),
        Ty::Any | Ty::Open => json!({}),
        Ty::Enum(values) => json!({ "enum": values }),
        Ty::List(item) => json!({ "type": "array", "items": of(item) }),
        Ty::Object(fields) => object(fields, &[]),
        Ty::Map(item) => json!({ "type": "object", "additionalProperties": of(item) }),
        Ty::Steps => json!({ "$ref": "#/$defs/steps" }),
        Ty::Triggers => json!({ "type": "array", "items": { "$ref": "#/$defs/trigger" } }),
        Ty::Schema => json!({ "type": "object" }),
        Ty::OneOf(options) => json!({ "anyOf": options.iter().map(of).collect::<Vec<_>>() }),
    }
}

/// One branch per kind: the kind key is required, and only its fields and the common ones allowed
fn step_schema() -> Value {
    let branches: Vec<Value> = tables::KINDS
        .iter()
        .map(|kind| {
            let key = Field { name: kind.key, ty: kind.ty, required: true, desc: kind.desc };
            let own: Vec<&Field> = std::iter::once(&key).chain(kind.fields.iter().filter(|f| tables::COMMON.iter().all(|c| c.name != f.name))).collect();
            let mut schema = object(tables::COMMON, &own);
            if let Some(map) = schema.as_object_mut() {
                map.insert("title".into(), json!(kind.key));
            }
            schema
        })
        .collect();
    json!({ "oneOf": branches })
}

fn trigger_schema() -> Value {
    let branches: Vec<Value> = tables::TRIGGERS
        .iter()
        .map(|trigger| {
            let key = Field { name: trigger.key, ty: trigger.ty, required: true, desc: trigger.desc };
            let own: Vec<&Field> = std::iter::once(&key).chain(trigger.siblings.iter()).collect();
            let mut schema = object(tables::TRIGGER_COMMON, &own);
            if let Some(map) = schema.as_object_mut() {
                map.insert("title".into(), json!(trigger.key));
            }
            schema
        })
        .collect();
    json!({ "oneOf": branches })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_has_every_kind_and_trigger() {
        let schema = automation_schema();
        assert_eq!(schema["properties"]["automation"]["const"], tables::VERSION);
        assert_eq!(schema["required"], json!(["automation", "name", "steps"]));
        assert_eq!(schema["$defs"]["step"]["oneOf"].as_array().map(Vec::len), Some(tables::KINDS.len()));
        assert_eq!(schema["$defs"]["trigger"]["oneOf"].as_array().map(Vec::len), Some(tables::TRIGGERS.len()));
        let ask = &schema["$defs"]["step"]["oneOf"][2];
        assert_eq!(ask["title"], "ask");
        assert!(ask["properties"]["output_schema"].is_object() && ask["properties"]["when"].is_object());
    }

    #[test]
    fn the_short_schema_has_every_kind_with_the_type_of_its_value() {
        let schema = short_schema();
        let step = &schema["properties"]["steps"]["items"]["properties"];
        assert!(tables::KINDS.iter().all(|k| step.get(k.key).is_some()));
        assert_eq!((&step["call"], &step["tool"]), (&json!({ "type": "string" }), &json!({ "type": "string" })));
        assert!(tables::TRIGGERS.iter().all(|t| schema["properties"]["on"]["items"]["properties"].get(t.key).is_some()));
        let text = schema.to_string();
        println!("{} characters: {text}", text.len());
        assert!(!text.contains("$ref") && text.len() < 2500, "it stands in the prompt of every job");
    }

    #[test]
    fn nested_project_and_bilateral_grants_share_the_format_contract() {
        let schema=automation_schema();
        let run=schema["$defs"]["step"]["oneOf"].as_array().unwrap().iter()
            .find(|step|step["title"]=="run").unwrap();
        assert_eq!(run["properties"]["project"]["type"],"string");
        assert_eq!(run["properties"]["wait"]["type"],"boolean");
        for field in ["projects","run_from"] {
            assert_eq!(schema["properties"]["permissions"]["properties"][field]["type"],"array");
            assert_eq!(schema["properties"]["permissions"]["properties"][field]["items"]["type"],"string");
        }
        let kind=tables::KINDS.iter().find(|kind|kind.key=="run").unwrap();
        assert!(kind.fields.iter().any(|field|field.name=="project"));
    }
}
