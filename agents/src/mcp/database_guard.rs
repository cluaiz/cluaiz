//! Pure binding rules; no process, settings or network access.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub(super) const ID: &str = "sql-database-write";
pub(super) const MONGO_ID: &str = "mongodb-write";
pub(super) fn is_write(name: &str) -> bool { matches!(name,ID | MONGO_ID) }
pub(super) fn project(setting: Option<&str>, current: &str) -> bool {
    !current.is_empty() && setting == Some(current)
}

/// Write tool discovery must never start a credential-bearing process.
pub(super) fn catalog(folder: &str, manifest: &Value) -> Result<Option<Vec<Value>>,&'static str> {
    let id = manifest["id"].as_str();
    if !is_write(folder) && !id.is_some_and(is_write) { return Ok(None); }
    let id = id.ok_or("Database write package identity required")?;
    if id != folder || !is_write(id) { return Err("Database write package identity mismatch"); }
    let tools = manifest["tools"].as_array().filter(|tools|tools.len()==1).ok_or("Static database write schema required")?;
    let expected = if id==ID {"execute_sql"} else {"insert-many"};
    if tools[0]["name"]!=expected || !tools[0]["inputSchema"].is_object() { return Err("Invalid static database write schema"); }
    Ok(Some(tools.clone()))
}

pub(super) fn input(name: &str, function: Option<&str>, value: &Value) -> Result<(), &'static str> {
    if name == MONGO_ID {
        let object = value.as_object().ok_or("Insert input must be an object")?;
        if function != Some("insert-many") || object.len() != 4 || value["connectionId"] != "preconfigured"
            || ["database","collection"].iter().any(|key|value[key].as_str().is_none_or(|s|s.is_empty() || s.len()>100 || s.contains('\0'))) {
            return Err("Use insert-many with a preconfigured connection, database, collection and documents");
        }
        let documents = value["documents"].as_array().ok_or("Documents array required")?;
        if !(1..=16).contains(&documents.len()) || documents.iter().any(|value|!value.is_object())
            || value.to_string().len() > 65536 { return Err("Use 1 to 16 documents within 65536 bytes"); }
        return Ok(());
    }
    if name != ID { return Err("Unknown database write connector"); }
    if function != Some("execute_sql") { return Err("Use execute_sql"); }
    let object = value.as_object().ok_or("SQL input must be an object")?;
    if object.len() != 1 { return Err("Only sql is accepted"); }
    let sql = object.get("sql").and_then(Value::as_str).ok_or("SQL text required")?;
    if sql.trim().is_empty() || sql.len() > 65536 || sql.contains('\0') {
        return Err("SQL must contain 1 to 65536 bytes without NUL");
    }
    Ok(())
}

pub(super) fn fingerprint(manifest: &[u8], env: &HashMap<String, String>, work: &Path) -> Result<[u8; 32], serde_json::Error> {
    let sorted: BTreeMap<_, _> = env.iter().collect();
    let bytes = serde_json::to_vec(&(manifest, sorted, work.to_string_lossy()))?;
    Ok(Sha256::digest(bytes).into())
}

pub(super) fn echoes(value: &Value, secrets: &[String]) -> bool {
    let contains = |text: &str|secrets.iter().filter(|secret|!secret.is_empty()).any(|secret| {
        text.contains(secret) || serde_json::to_string(secret).ok()
            .is_some_and(|encoded|text.contains(&encoded[1..encoded.len()-1]))
    });
    match value {
        Value::String(text) => contains(text),
        Value::Array(values) => values.iter().any(|value|echoes(value,secrets)),
        Value::Object(values) => values.iter().any(|(key,value)|contains(key) || echoes(value,secrets)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn write_discovery_is_static_and_missing_or_renamed_packages_fail_closed() {
        let manifest = json!({"id":ID,"tools":[{"name":"execute_sql","inputSchema":{"type":"object"}}]});
        assert_eq!(catalog(ID,&manifest).unwrap().unwrap().len(),1);
        assert!(catalog(ID,&json!({"id":ID})).is_err());
        assert!(catalog(ID,&json!({"tools":manifest["tools"]})).is_err());
        assert!(catalog("renamed",&manifest).is_err());
        assert!(catalog(ID,&json!({"id":"other","tools":manifest["tools"]})).is_err());
        assert_eq!(catalog("browser",&json!({"id":"browser"})).unwrap(),None);
    }
    #[test]
    fn sql_shape_has_no_model_authorisation_or_connection_override() {
        assert!(input(ID,Some("execute_sql"), &json!({"sql":"UPDATE fixture SET n=1"})).is_ok());
        for value in [json!({}), json!({"sql":" "}), json!({"sql":2}), json!({"sql":"SELECT 1", "approved":true}),
            json!({"sql":"SELECT 1", "connection":"forged"}), json!({"sql":"\0"}), json!({"sql":"x".repeat(65537)})] {
            assert!(input(ID,Some("execute_sql"), &value).is_err());
        }
        assert!(input(ID,Some("connect"), &json!({"sql":"SELECT 1"})).is_err());
        assert!(input(ID,None, &json!({"sql":"SELECT 1"})).is_err());
    }
    #[test]
    fn mongodb_inserts_are_bounded_and_cannot_select_another_connection() {
        let valid = json!({"connectionId":"preconfigured","database":"fixture","collection":"items","documents":[{"label":"approved"}]});
        assert!(input(MONGO_ID,Some("insert-many"),&valid).is_ok());
        for (key,value) in [("connectionId",json!("another")),("documents",json!([])),
            ("documents",json!(vec![json!({});17])),("documents",json!(["not a document"])),
            ("documents",json!([{"text":"x".repeat(65536)}])),("database",json!("")),("approved",json!(true))] {
            let mut invalid = valid.clone(); invalid[key] = value;
            assert!(input(MONGO_ID,Some("insert-many"),&invalid).is_err());
        }
        assert!(input(MONGO_ID,Some("delete-many"),&valid).is_err());
        assert!(input("other",Some("insert-many"),&valid).is_err());
    }
    #[test]
    fn escaped_credentials_are_checked_after_json_decoding() {
        let secret = "synthetic-\"value\\हिंदी".to_string();
        let encoded = serde_json::to_string(&json!({"content":[{"text":secret}]})).expect("fixture JSON");
        let parsed: Value = serde_json::from_str(&encoded).expect("fixture JSON");
        assert!(echoes(&parsed,&[secret.clone()]));
        assert!(echoes(&json!({"text":encoded}),&[secret.clone()]));
        assert!(echoes(&json!({secret.clone():true}),&[secret.clone()]));
        assert!(!echoes(&json!({"label":"fixture"}),&[secret]));
    }
    #[test]
    fn configuration_binding_uses_actual_credentials_manifest_and_workspace() -> Result<(), serde_json::Error> {
        let env = HashMap::from([("DSN".into(),"synthetic-a".into()),("MODE".into(),"write".into())]);
        let fingerprint = super::fingerprint(b"manifest", &env, Path::new("project-a"))?;
        let reversed = HashMap::from([("MODE".into(),"write".into()),("DSN".into(),"synthetic-a".into())]);
        assert_eq!(fingerprint, super::fingerprint(b"manifest", &reversed, Path::new("project-a"))?);
        let mut changed = env.clone(); changed.insert("DSN".into(),"synthetic-b".into());
        assert_ne!(fingerprint, super::fingerprint(b"manifest", &changed, Path::new("project-a"))?);
        assert_ne!(fingerprint, super::fingerprint(b"changed", &env, Path::new("project-a"))?);
        assert_ne!(fingerprint, super::fingerprint(b"manifest", &env, Path::new("project-b"))?);
        Ok(())
    }
    #[test]
    fn database_account_opt_in_is_for_one_exact_project() {
        assert!(project(Some("project-a"),"project-a"));
        assert!(!project(Some("project-a"),"project-b"));
        assert!(!project(Some("*"),"project-a"));
        assert!(!project(None,"project-a"));
        assert!(!project(Some(""),""));
    }
}
