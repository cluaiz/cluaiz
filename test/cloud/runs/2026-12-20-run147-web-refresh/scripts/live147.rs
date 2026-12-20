use cluaiz_agents::plugins::{net::NetAccess, wasm};
use serde_json::{json, Value};

#[test]
fn live_refresh() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(std::env::var("RUN_DIR")?);
    let path =
        root.join("plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm");
    let call = |input: &Value, name: &str| -> anyhow::Result<Value> {
        let net = NetAccess::for_hosts(vec!["www.sitemaps.org".into()]);
        let bytes = wasm::run_file(&path, &serde_json::to_vec(input)?, None, net)?;
        let reply: Value = serde_json::from_slice(&bytes)?;
        std::fs::write(
            root.join(format!("logs147/{name}.json")),
            serde_json::to_vec_pretty(&reply)?,
        )?;
        Ok(reply)
    };
    let mut input = json!({"url":"https://www.sitemaps.org/protocol.html",
        "refresh":{},"selector":"title"});
    let first = call(&input, "first")?;
    assert_eq!(first["status"], "success", "{first}");
    assert_eq!(first["http_status"], 200);
    assert!(first["refresh"]["etag"].is_string());
    assert_eq!(first["items"][0], "sitemaps.org - Protocol");
    input["refresh"] = first["refresh"].clone();
    let second = call(&input, "second")?;
    assert_eq!(second["status"], "not_modified", "{second}");
    assert_eq!(second["http_status"], 304);
    assert!(second.get("items").is_none());
    assert_eq!(second["refresh"], first["refresh"]);
    Ok(())
}
