use cluaiz_agents::plugins::{net::NetAccess, wasm};
use serde_json::{json, Value};

#[test]
fn live_sitemap() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(std::env::var("RUN_DIR")?);
    let path =
        root.join("plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm");
    let call = |input: &Value, name: &str| -> anyhow::Result<Value> {
        let net = NetAccess::for_hosts(vec!["www.sitemaps.org".into()]);
        let bytes = wasm::run_file(&path, &serde_json::to_vec(input)?, None, net)?;
        let reply: Value = serde_json::from_slice(&bytes)?;
        std::fs::write(
            root.join(format!("logs146/{name}.json")),
            serde_json::to_vec_pretty(&reply)?,
        )?;
        Ok(reply)
    };
    let mut input = json!({"crawl_url":"https://www.sitemaps.org/","max_pages":1,"max_chars":160,
        "sitemap_url":"https://www.sitemaps.org/sitemap.xml",
        "include_paths":["/protocol.html","/faq.html"],"exclude_paths":["/faq.html"]});
    let first = call(&input, "first")?;
    assert_eq!(first["sitemap_requests"], 1, "{first}");
    assert_eq!(first["pages"][0]["status"], "success");
    assert_eq!(first["pending"], 1);
    assert_eq!(first["sitemap_truncated"], false);
    input["continuation"] = first["continuation"].clone();
    let second = call(&input, "second")?;
    assert_eq!(second["sitemap_requests"], 0);
    assert_eq!(
        second["pages"][0]["url"],
        "https://www.sitemaps.org/protocol.html"
    );
    assert_eq!(second["status"], "success");
    assert_eq!(second["pending"], 0);
    Ok(())
}
