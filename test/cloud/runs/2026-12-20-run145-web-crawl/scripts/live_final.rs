use cluaiz_agents::plugins::{net::NetAccess, wasm};
use serde_json::{Value,json};

#[test]
fn vm_crawl() -> anyhow::Result<()> {
    let root = std::path::PathBuf::from(std::env::var("RUN_DIR")?);
    let path = root.join("plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm");
    let net = || NetAccess::for_hosts(vec!["www.iana.org".into()]);
    let input=json!({"crawl_url":"https://www.iana.org/help/example-domains","depth":1,"max_pages":3,"max_chars":160});
    let answer=wasm::run_file(&path,&serde_json::to_vec(&input)?,None,net())?;
    let value: Value=serde_json::from_slice(&answer)?;
    std::fs::write(root.join("logs145/live.json"),serde_json::to_vec_pretty(&value)?)?;
    let pages=value["pages"].as_array().ok_or_else(|| anyhow::anyhow!("No pages: {}",value["message"]))?;
    assert_eq!(pages.len(),3);
    assert_eq!(pages[0]["title"],"Example Domains");
    assert_eq!(pages[1]["depth"],1);
    assert_eq!(pages[2]["depth"],1);
    assert_eq!(pages[1]["parent"], input["crawl_url"]);
    assert!(pages.iter().all(|v|v["status"]=="success"));
    let mut follow=input.clone();
    follow["continuation"]=value["continuation"].clone();
    follow["max_pages"]=json!(1);
    let next=wasm::run_file(&path,&serde_json::to_vec(&follow)?,None,net())?;
    let batch:Value=serde_json::from_slice(&next)?;
    std::fs::write(root.join("logs145/resumed.json"),serde_json::to_vec_pretty(&batch)?)?;
    assert_eq!(batch["pages"][0]["url"],value["continuation"]["pending"][0]["url"]);
    assert_eq!(batch["pages"][0]["status"],"success");
    assert!(!pages.iter().any(|p|p["url"]==batch["pages"][0]["url"]));
    Ok(())
}
