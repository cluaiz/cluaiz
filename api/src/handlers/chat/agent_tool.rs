//! `agent_run`: the main model hands a task to one of the session's agents
//! (`cluaiz_agents::memory::agents`). Offered only when the chat's session has agents; the call runs
//! the agent through `agents.run` (its own conversation, its AGENT.md), the parent session records
//! the question (author: the agent that asked, with its model) and the answer (author: the agent),
//! and one `agent_run` activity line is written.

use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::{atomic::AtomicBool, Arc};

/// The tool's function name
pub const AGENT_RUN_TOOL: &str = "agent_run";
/// Most agents nested in each other (`s/agents/a/agents/b/...`) that may still call one more
const MAX_DEPTH: usize = 4;
/// Most characters of an agent's description in the tool's description
const MAX_DESCRIPTION_CHARS: usize = 200;

/// The schema of `agent_run` for `session`'s agents and those kept in its folders (`.agents/agents/`), None when
/// there are none (or it is nested too deep)
pub fn schema(session: &str, kept: &[cluaiz_agents::workspace::AgentFile]) -> anyhow::Result<Option<Value>> {
    if session.matches("/agents/").count() >= MAX_DEPTH {
        return Ok(None);
    }
    let mut agents = cluaiz_agents::memory::agents::list(session)?;
    // The worker of one background job is no agent the chat hands tasks to
    agents.retain(|a| a.role.as_deref() != Some(crate::cep::methods::agents::JOB_ROLE));
    // One that the chat has already is the chat's own copy
    if !session.contains("/agents/") {
        let new: Vec<_> = kept.iter().filter(|file| cluaiz_agents::memory::agents::valid_path(&file.id) && !agents.iter().any(|agent| agent.name == file.id)).map(|file| file.for_chat()).collect();
        agents.extend(new);
    }
    if agents.is_empty() {
        return Ok(None);
    }
    let names: Vec<&str> = agents.iter().map(|a| a.name.as_str()).collect();
    let lines: Vec<String> = agents
        .iter()
        .map(|a| {
            let about: String = a.description.chars().take(MAX_DESCRIPTION_CHARS).collect();
            if about.trim().is_empty() { format!("- {}", a.name) } else { format!("- {}: {}", a.name, about.trim()) }
        })
        .collect();
    Ok(Some(json!({"type": "function", "function": {
        "name": AGENT_RUN_TOOL,
        "description": format!(
            "Give a task to one of this chat's agents. It works on it in its own conversation and returns its answer. Agents:\n{}",
            lines.join("\n")
        ),
        "parameters": {"type": "object", "properties": {
            "name": {"type": "string", "enum": names},
            "message": {"type": "string", "description": "The task, with everything the agent needs to know"}
        }, "required": ["name", "message"]}
    }})))
}

/// Runs the call: the agent's answer, or why it did not answer. `model` is the asking model (the
/// author of the question in the session). `stop`: the flag of the asking turn, which ends the agent's too.
pub fn run(state: Arc<crate::AppState>, session: String, model: String, arguments: String, stop: Arc<AtomicBool>) -> Pin<Box<dyn Future<Output = String> + Send>> {
    // Boxed: the agent's own turn goes through the chat pipeline, which may call this again
    Box::pin(async move {
        let args: Value = serde_json::from_str(&arguments).unwrap_or_default();
        let name = args["name"].as_str().unwrap_or("").trim().to_string();
        let message = args["message"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() || message.is_empty() {
            return "agent_run needs the agent's name and a message.".to_string();
        }
        if !cluaiz_agents::memory::agents::valid_path(&name) {
            return format!("There is no agent '{name}' in this chat.");
        }
        let definition = match cluaiz_agents::memory::agents::get(&session, &name) { Ok(definition) => definition, Err(error) => return format!("The agent store could not be read: {error}") };
        if definition.is_none() {
            let (session, name) = (session.clone(), name.clone());
            match tokio::task::spawn_blocking(move || crate::cep::methods::agents::take_kept(&session, &name).map(|taken| (taken, name))).await {
                Ok(Ok((true, _))) => {}
                Ok(Ok((false, name))) => return format!("There is no agent '{name}' in this chat."),
                Ok(Err(error)) => return format!("The agent store could not be read: {}", error.message),
                Err(_) => return "The agent store could not be read.".to_string(),
            }
        }
        let asker = cluaiz_agents::memory::events::agent_author(&asker_name(&session), &model);
        match crate::cep::methods::agents::run(state, session, name.clone(), message, None, asker, Some(stop)).await {
            Ok(answer) => {
                let text = answer["answer"].as_str().unwrap_or_default();
                if text.trim().is_empty() { format!("{name} gave no answer.") } else { format!("{name} answered:\n{text}") }
            }
            Err(e) => format!("{name} could not answer: {}", e.message),
        }
    })
}

/// Who asks: `main` in a chat, or the agent whose session this is
fn asker_name(session: &str) -> String {
    session.rsplit_once("/agents/").map_or("main", |(_, name)| name).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asker_is_main_or_the_agent() {
        assert_eq!(asker_name("s_1"), "main");
        assert_eq!(asker_name("s_1/agents/raman"), "raman");
        assert_eq!(asker_name("s_1/agents/raman/agents/researcher"), "researcher");
    }

    #[test]
    fn too_deep_gets_no_tool() -> anyhow::Result<()> {
        let deep = "s/agents/a/agents/b/agents/c/agents/d";
        assert!(schema(deep, &[])?.is_none());
        Ok(())
    }
}
