//! Agents inside a session. An agent is a folder in its session, `agents/<name>/`, with its
//! definition `AGENT.md` and its own conversation (the same session files: `session.json`,
//! `events.jsonl`, `kv/`); its session id is `<session>/agents/<name>`. An agent's folder may hold
//! agents of its own (`<session>/agents/<name>/agents/<child>`), so agents nest without any other
//! code. Agents exist only inside sessions: users, organisations and projects hold none.
//! With a database primary, definitions are records containing the same AGENT.md text;
//! the session's conversations continue through their existing event store.
//!
//! `AGENT.md`:
//!
//! ```text
//! ---
//! name: raman
//! description: CTO assistant. Plans tech work, reviews code.
//! role: cto
//! model: qwen3-4b-gguf-Q4_K_M       # leave out: the model of the request that runs it
//! tools: all                       # all (default), none, or a list of tool ids
//! skills: [review]
//! agents: [researcher]             # agents it may call
//! ---
//! You are Raman, the CTO assistant. Answer short.   <- the system prompt
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use super::backends::records;

/// What a session's agent is: the front matter of its `AGENT.md` and the text after it
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentDef {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Installed model id or `<provider>/<model>`; `None`: the model of the request that runs it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// `"all"` (default), `"none"`, or a list of tool ids
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Agents of the same session it may call
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    /// The system prompt (the text after the front matter)
    #[serde(default, skip_serializing)]
    pub instructions: String,
}

/// The session id of agent `path` (`raman`, or `raman/researcher` for a nested one) in `session`
pub fn agent_session(session: &str, path: &str) -> String {
    let mut id = session.to_string();
    for name in path.split('/') {
        id.push_str("/agents/");
        id.push_str(name);
    }
    id
}

/// Whether `path` names agents only by plain names (`raman`, `raman/researcher`)
pub fn valid_path(path: &str) -> bool {
    !path.is_empty() && path.split('/').count() <= 8 && path.split('/').all(super::directory::valid_id)
}

/// The folder of a session (its agents are in `agents/`)
fn folder(session: &str) -> PathBuf {
    cluaiz_core::EnvironmentManager::current().session_dir(session)
}

/// Reads an `AGENT.md`
pub fn parse(text: &str) -> Result<AgentDef> {
    let text = text.trim_start_matches('\u{feff}');
    let rest = text.strip_prefix("---").context("AGENT.md starts with a --- front matter")?;
    let end = rest.find("\n---").context("the front matter has no closing ---")?;
    let mut def: AgentDef = serde_yaml::from_str(&rest[..end]).context("the front matter is not valid YAML")?;
    def.instructions = rest[end + 4..].trim_start_matches(['\r', '\n']).trim_end().to_string();
    anyhow::ensure!(super::directory::valid_id(&def.name), "`name` is letters, digits, _ or -");
    Ok(def)
}

/// Writes an `AGENT.md` back from a definition
pub fn render(def: &AgentDef) -> String {
    let front = serde_yaml::to_string(def).unwrap_or_default();
    format!("---\n{}---\n{}\n", front, def.instructions)
}

/// The agent `path` of `session`
fn organisation(session: &str) -> Result<String> {
    let root = session.split('/').next().unwrap_or(session);
    Ok(super::directory::org_of(&super::store_for(root).header(root)?.unwrap_or_default()))
}

fn stored(id: &str, body: &str) -> Result<AgentDef> {
    let def = parse(body)?;
    anyhow::ensure!(id.rsplit('/').next() == Some(def.name.as_str()), "Stored agent name does not match its id");
    Ok(def)
}

pub fn get(session: &str, path: &str) -> Result<Option<AgentDef>> {
    anyhow::ensure!(valid_path(path), "Invalid agent path");
    let id = agent_session(session, path);
    if !records::files_primary("agent", &id)? {
        return records::get_for_org("agent", &id, &organisation(session)?)?.map(|body| stored(&id, &body)).transpose();
    }
    let file = folder(&id).join("AGENT.md");
    Ok(std::fs::read_to_string(file).ok().and_then(|body| parse(&body).ok()))
}

/// Saves the agent `path` of `session`; its folder is made when new
pub fn save(session: &str, path: &str, def: &AgentDef) -> Result<()> {
    anyhow::ensure!(valid_path(path) && path.rsplit('/').next() == Some(def.name.as_str()), "Invalid agent name or path");
    let id = agent_session(session, path);
    let org = organisation(session)?;
    records::validate_native("agent", &id)?;
    if records::files_primary("agent", &id)? {
        let dir = folder(&id);
        std::fs::create_dir_all(&dir)?;
        let temp = dir.join("AGENT.md.part");
        std::fs::write(&temp, render(def))?;
        std::fs::rename(&temp, dir.join("AGENT.md"))?;
    }
    records::put_native("agent", &id, &org, &render(def))?;
    Ok(())
}

/// The agents directly inside `session` (an agent's session lists its own agents)
pub fn list(session: &str) -> Result<Vec<AgentDef>> {
    let prefix = format!("{session}/agents/");
    if !records::files_primary("agent", &prefix)? {
        let mut agents = Vec::new();
        for (id, body) in records::list_prefix_for_org("agent", &prefix, &organisation(session)?)? {
            if id.strip_prefix(&prefix).is_some_and(|tail| !tail.contains('/')) { agents.push(stored(&id, &body)?); }
        }
        agents.sort_by(|a, b| a.name.cmp(&b.name));
        return Ok(agents);
    }
    let mut agents: Vec<AgentDef> = std::fs::read_dir(folder(session).join("agents"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("AGENT.md")).ok())
        .filter_map(|text| parse(&text).ok())
        .collect();
    agents.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(agents)
}

/// Removes definition records with the session tree; native folders are removed by its caller.
pub fn delete_tree(session: &str) -> Result<()> {
    for def in list(session)? { delete_tree(&agent_session(session, &def.name))?; }
    if session.contains("/agents/") { records::delete_native("agent", session)?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_md_round_trip_and_paths() {
        let text = "---\nname: raman\ndescription: CTO assistant\nrole: cto\nmodel: qwen3-4b\ntools: all\nagents: [researcher]\n---\nYou are Raman.\nAnswer short.\n";
        let def = parse(text).unwrap();
        assert_eq!((def.name.as_str(), def.role.as_deref(), def.model.as_deref()), ("raman", Some("cto"), Some("qwen3-4b")));
        assert_eq!(def.agents, ["researcher"]);
        assert_eq!(def.instructions, "You are Raman.\nAnswer short.");
        assert_eq!(parse(&render(&def)).unwrap(), def);
        assert!(parse("no front matter").is_err());
        assert!(parse("---\nname: ../x\n---\nhi").is_err());
        assert_eq!(agent_session("s1", "raman/researcher"), "s1/agents/raman/agents/researcher");
        assert!(valid_path("raman/researcher") && !valid_path("raman/../x") && !valid_path(""));
    }
}

#[cfg(test)]
#[path = "test_native_records.rs"]
mod native_tests;
#[cfg(test)]
#[path = "test_agents_primary.rs"]
mod primary_tests;
