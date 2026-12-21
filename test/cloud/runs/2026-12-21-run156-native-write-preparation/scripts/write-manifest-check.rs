// Compile only this wrapper and the actual Engine parser with cached dependencies.
#[path = "../../../../../agents/src/mcp/manifest.rs"]
mod manifest;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tools = std::path::PathBuf::from(std::env::var_os("QA040_TOOLS").ok_or("QA040_TOOLS required")?);
    for (id, command) in [("mongodb-write", "npx"), ("sql-database-write", "node")] {
        let file = tools.join("mcp").join(id).join("package.json");
        let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
        let parsed = manifest::McpManifestParser::parse_file(&file).ok_or("Actual MCP parser rejected manifest")?;
        assert_eq!(parsed.name, id);
        let execution = parsed.execution.ok_or("Missing execution")?;
        assert_eq!(execution.command, command);
        assert!(execution.url.is_none());
        let expected: Vec<String> = serde_json::from_value(raw["execution"]["args"].clone())?;
        assert_eq!(execution.args, expected);
        println!("{id}: actual Engine MCP parser PASS");
    }
    println!("2 manifest parse checks passed; no MCP server started");
    Ok(())
}
