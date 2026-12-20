use cluaiz_agents::plugins::{net::NetAccess, wasm};
use serde_json::{json, Value};

#[test]
fn live_http() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(std::env::var("RUN_DIR")?);
    let path =
        root.join("plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_http_request.wasm");
    let call = |input: &Value, name: &str| -> anyhow::Result<Value> {
        let net = NetAccess::for_hosts(vec!["api.github.com".into()]);
        let bytes = wasm::run_file(&path, &serde_json::to_vec(input)?, None, net)?;
        let reply: Value = serde_json::from_slice(&bytes)?;
        std::fs::write(
            root.join(format!("logs149/{name}.json")),
            serde_json::to_vec_pretty(&reply)?,
        )?;
        Ok(reply)
    };
    let url = "https://api.github.com/repos/rust-lang/rust";
    let invalid = call(&json!({"url":url,"method":"DELETE"}), "invalid")?;
    assert_eq!(invalid["code"], "bad_request");
    let denied = call(&json!({"url":"https://example.org/"}), "denied")?;
    assert_eq!(denied["code"], "no_permission");
    let get = call(
        &json!({"url":url, "headers":{"Accept":"application/json"},"max_bytes":32768}),
        "get",
    )?;
    assert_eq!(get["http_status"], 200, "{get}");
    assert_eq!(get["json"]["full_name"], "rust-lang/rust");
    assert_eq!(get["truncated"], false);
    let head = call(&json!({"url":url,"method":"HEAD"}), "head")?;
    assert_eq!(head["http_status"], 200, "{head}");
    assert!(head.get("json").is_none());
    let options = call(&json!({"url":url,"method":"OPTIONS"}), "options")?;
    assert_eq!(options["status"], "response", "{options}");
    Ok(())
}
