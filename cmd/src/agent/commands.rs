//! The existing agent commands, shared by plain help and terminal completion.

use cluaiz_terminal::app::Suggestion;

pub const COMMANDS: &[(&str, &str)] = &[
    ("/model", "Change the model"),
    ("/mode", "Security mode: Full Access, Workspace-Gated, Strict Approval (as in the App), Plan"),
    ("/think", "Thinking: auto, on, off"),
    ("/effort", "Thinking effort: auto, low, medium, high, max"),
    ("/theme", "Colours of this screen"),
    ("/clear", "Start a new conversation"),
    ("/plan", "Where the model runs: GPU / RAM blocks, context, KV cache, memory, and why"),
    ("/compact", "Replace the conversation with a summary to free context"),
    ("/undo", "Put back the files the last request changed"),
    ("/rewind", "Checkpoints of this conversation; /rewind <n> puts files and conversation back to before request n"),
    ("/diff", "git diff of the files the last request changed"),
    ("/code", "Open the folder in VS Code with the changed files (/code <path>: that file)"),
    ("/init", "The model reads this project (code or documents) and writes .agents/AGENTS.md"),
    ("/memory", "AGENTS.md instructions, rules and memory facts in use (~/.cluaiz/CLUAIZ.md, .agents/)"),
    ("/skills", "The SKILL.md skills the model can use (.agents/skills, ~/.cluaiz/workspace/.agents/skills)"),
    ("/rules", "Allow and deny rules in use, from ~/.cluaiz/config/agent.json, .agents/settings.json, .agents/settings.local.json"),
    ("/sessions", "Saved conversations of this folder (--continue / --resume <id>)"),
    ("!<command>", "Run a shell command yourself; the agent sees its output"),
    ("/help", "Commands and keyboard shortcuts"),
    ("/bye", "Close the agent"),
];

pub fn help() -> String {
    COMMANDS.iter().map(|(name, description)| format!("{name:<12} {description}")).collect::<Vec<_>>().join("\n")
}

pub fn suggestions(prefix: &str) -> Vec<Suggestion> {
    COMMANDS
        .iter()
        .filter(|(name, _)| name.starts_with(prefix))
        .map(|(name, description)| Suggestion { value: (*name).into(), description: (*description).into() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_help_and_suggestions_are_the_built_in_commands() {
        let offered: Vec<String> = suggestions("/").into_iter().map(|s| s.value).collect();
        let listed: Vec<&str> = COMMANDS.iter().map(|(name, _)| *name).filter(|name| name.starts_with('/')).collect();
        assert_eq!(offered, listed);
        assert!(suggestions("/re").iter().any(|s| s.value == "/rewind"));
        assert_eq!(help().lines().count(), COMMANDS.len());
    }
}
