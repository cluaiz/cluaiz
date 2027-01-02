//! `workspace.*`: the Engine's workspace folder, and the agent files of a project in it
//! (`cluaiz_agents::workspace`): its AGENTS.md instructions, the rules and skills of
//! its `.agents/` folders, and its memory (`.agents/memory/`).

use crate::cep::{roots, CallCtx};
use cluaiz_agents::workspace::{memory, sources::Source, Item, Kind, Workspace};
use cluaiz_cep::{Call, CepError, Meta, NoParams, Registry, Scope};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetParams {
    /// An existing folder: absolute, or relative to the current workspace
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FolderParams {
    /// The project folder: absolute, or relative to the workspace (default: the workspace)
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemParams {
    /// The item's name, as `workspace.index` lists it (an instruction file by its label, e.g. `.agents/AGENTS.md`)
    /// or a saved page as `<website>/<page>`
    name: String,
    /// rule, skill, memory, website or api, when two items share a name
    kind: Option<String>,
    /// The project folder (default: the workspace)
    path: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveParams {
    /// A short name for the subject, e.g. `deploy-port`; it becomes the file name
    name: String,
    /// The fact, 1 to 2000 characters
    fact: String,
    /// Where it came from, e.g. `Cluaiz App, chat 12` (default: `cep`)
    source: Option<String>,
    /// The project folder (default: the workspace)
    path: Option<String>,
    /// The name of a live fact this one corrects or updates: its file gets the new text. Without
    /// it nothing is replaced; `similar` in the result lists facts that may be about the same thing
    #[serde(default)]
    replaces: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ForgetParams {
    /// The fact's name, e.g. `deploy-port`
    name: String,
    /// The project folder (default: the workspace)
    path: Option<String>,
}

/// The project's agent files for a folder the caller may read
async fn scan(ctx: &CallCtx, call: &Call, path: Option<&str>) -> Result<Workspace, CepError> {
    let workspace = ctx.state.current_workspace_dir.read().await.clone();
    let dir = roots::resolve(path.unwrap_or("."), &workspace, false)?;
    call.check_path(&dir)?;
    if !dir.is_dir() {
        return Err(roots::invalid("path", "The project folder must be a directory"));
    }
    let user = call.principal.user.clone();
    let mut workspace = Workspace::for_folder_as(&dir, &[], &user);
    // A linked project's sources are in the Cluaiz home, which may be outside the caller's roots
    workspace.sources.items.retain(|source| call.principal.within_roots(&source.folder));
    available(workspace)
}

fn available(workspace: Workspace) -> Result<Workspace, CepError> {
    if let Some(error) = &workspace.memory_error { return Err(CepError::unavailable("project_memory_unavailable", error)); }
    Ok(workspace)
}

fn item_json(item: &Item) -> serde_json::Value {
    let mut value = json!({
        "kind": item.kind.name(),
        "name": item.name,
        "description": item.description,
        "path": roots::display(&item.path),
        "found_in": item.source,
    });
    if item.kind == Kind::Rule {
        value["trigger"] = json!(item.trigger);
        value["globs"] = json!(item.globs);
    }
    if item.kind == Kind::Memory {
        value["status"] = json!(if item.superseded_by.is_some() { "superseded" } else { "confirmed" });
        value["superseded_by"] = json!(item.superseded_by.as_deref().filter(|name| !name.is_empty()));
    }
    value
}

fn source_json(source: &Source) -> serde_json::Value {
    let mut value = json!({
        "kind": source.kind.name(),
        "name": source.name,
        "description": source.note(),
        "url": source.url(),
        "path": roots::display(&source.folder.join("source.json")),
        "found_in": source.found_in,
    });
    value[if source.kind == Kind::Website { "pages" } else { "endpoints" }] = json!(source.count());
    value
}

fn index_json(workspace: &Workspace) -> serde_json::Value {
    let list = |items: &[Item]| items.iter().map(item_json).collect::<Vec<_>>();
    json!({
        "root": roots::display(&workspace.root),
        "instructions": workspace.instructions.iter().map(|file| json!({ "label": file.label, "path": roots::display(&file.path), "chars": file.total })).collect::<Vec<_>>(),
        "rules": list(&workspace.rules),
        "skills": list(&workspace.skills),
        "memory": list(&workspace.memory),
        "agents": workspace.agents.iter().map(|agent| json!({ "id": agent.id, "name": agent.def.name, "description": agent.def.description, "model": agent.def.model, "path": roots::display(&agent.path), "found_in": agent.source })).collect::<Vec<_>>(),
        "sources": workspace.sources.items.iter().map(source_json).collect::<Vec<_>>(),
        "problems": workspace.problems,
    })
}

fn fact_example() -> serde_json::Value {
    json!({ "kind": "memory", "name": "test-command", "description": "The tests run with npm run check.", "path": "/project/.agents/memory/test-command.md", "found_in": ".agents/memory", "status": "confirmed", "superseded_by": null })
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "workspace.index",
            Meta::new(Scope::Read, "A project's agent files: AGENTS.md instructions, rules with their trigger, skills, memory facts and kept agents, with name and description, and its sources (saved websites and external APIs)")
                .error(-32602, "invalid_params", "The path is not a folder, or is drive-relative / root-relative")
                .error(-32002, "forbidden", "The folder is outside the caller's roots (`data.needs: \"roots\"`)")
                .example(
                    json!({}),
                    json!({
                        "root": "/project",
                        "instructions": [{ "label": ".agents/AGENTS.md", "path": "/project/.agents/AGENTS.md", "chars": 1840 }],
                        "rules": [{ "kind": "rule", "name": "style", "description": "Code style for the Rust crates", "path": "/project/.agents/rules/style.md", "found_in": ".agents/rules", "trigger": "model_decision", "globs": [] }],
                        "skills": [{ "kind": "skill", "name": "release", "description": "Cut a release", "path": "/project/.agents/skills/release/SKILL.md", "found_in": ".agents/skills" }],
                        "memory": [fact_example()],
                        "agents": [{ "id": "agent_b82c5e0d41f7a936", "name": "raman", "description": "CTO assistant", "model": null, "path": "/project/.agents/agents/agent_b82c5e0d41f7a936/AGENT.md", "found_in": ".agents/agents" }],
                        "sources": [{ "kind": "website", "name": "Help centre", "description": "Refund rules", "url": "https://example.com/help", "pages": 12, "path": "C:/Users/me/.cluaiz/workspace/project/sources/websites/help-centre/source.json", "found_in": "sources/websites" }],
                        "problems": []
                    }),
                ),
            |ctx: CallCtx, call: Call, p: FolderParams| async move { Ok(index_json(&scan(&ctx, &call, p.path.as_deref()).await?)) },
        )
        .add(
            "workspace.item",
            Meta::new(Scope::Read, "The text of one rule, skill, memory fact, instruction file, saved web page or external API of a project, without its front matter")
                .error(-32602, "invalid_params", "`kind` is not rule, skill, memory, website or api")
                .error(-32004, "item_not_found", "Nothing of that name; `error.message` lists the names")
                .error(-32002, "forbidden", "The folder or the item's file is outside the caller's roots")
                .example(
                    json!({ "name": "release", "kind": "skill" }),
                    json!({ "kind": "skill", "name": "release", "description": "Cut a release", "path": "/project/.agents/skills/release/SKILL.md", "found_in": ".agents/skills", "text": "1. Set the new version in Cargo.toml.\n2. Tag it." }),
                ),
            |ctx: CallCtx, call: Call, p: ItemParams| async move {
                let workspace = scan(&ctx, &call, p.path.as_deref()).await?;
                let kind = match p.kind.as_deref() {
                    Some(kind) => Some(Kind::parse(kind).ok_or_else(|| roots::invalid("kind", "kind is rule, skill, memory, website or api"))?),
                    None => None,
                };
                let name = p.name.trim();
                // A replaced fact is not in the index, but can still be read
                let item = workspace
                    .find(name, kind)
                    .or_else(|| workspace.memory.iter().find(|fact| kind.is_none_or(|k| k == Kind::Memory) && fact.name.eq_ignore_ascii_case(name)));
                if let Some(item) = item {
                    call.check_path(&item.path)?;
                    let text = item.body().map_err(|error| CepError::unavailable("item_unreadable", error))?;
                    let mut value = item_json(item);
                    value["text"] = json!(text);
                    return Ok(value);
                }
                if let Some(file) = workspace.instructions.iter().find(|file| kind.is_none() && file.label.eq_ignore_ascii_case(name)) {
                    call.check_path(&file.path)?;
                    let text = std::fs::read_to_string(&file.path).map_err(|error| roots::io_error("read", error))?;
                    return Ok(json!({ "kind": "instructions", "name": file.label, "path": roots::display(&file.path), "text": cluaiz_agents::workspace::split_front_matter(&text).1 }));
                }
                if let Some(read) = workspace.sources.read(name, kind) {
                    let (_, text) = read.map_err(|error| CepError::not_found("item_not_found", error))?;
                    let owner = name.split('/').next().unwrap_or(name);
                    let source = workspace.sources.items.iter().find(|source| kind.is_none_or(|kind| kind == source.kind) && source.name.eq_ignore_ascii_case(owner));
                    let mut value = source.map(source_json).unwrap_or_else(|| json!({ "kind": "sources" }));
                    value["name"] = json!(name);
                    value["text"] = json!(text);
                    return Ok(value);
                }
                let names: Vec<&str> = workspace.index().map(|item| item.name.as_str()).chain(workspace.instructions.iter().map(|file| file.label.as_str())).chain(workspace.sources.items.iter().map(|source| source.name.as_str())).collect();
                Err(CepError::not_found("item_not_found", format!("Nothing named {name}; names: {}", names.join(", "))))
            },
        )
        .add(
            "workspace.memory",
            Meta::new(Scope::Read, "A project's memory facts (`.agents/memory/`), live and replaced, with their text")
                .error(-32002, "forbidden", "The folder is outside the caller's roots")
                .example(
                    json!({}),
                    json!({ "facts": [{ "kind": "memory", "name": "test-command", "description": "The tests run with npm run check.", "path": "/project/.agents/memory/test-command.md", "found_in": ".agents/memory", "status": "confirmed", "superseded_by": null, "text": "The tests run with npm run check." }] }),
                ),
            |ctx: CallCtx, call: Call, p: FolderParams| async move {
                let workspace = scan(&ctx, &call, p.path.as_deref()).await?;
                let facts: Vec<_> = workspace
                    .memory
                    .iter()
                    .map(|fact| {
                        let mut value = item_json(fact);
                        value["text"] = json!(fact.body().map_err(|error| CepError::unavailable("item_unreadable", error))?);
                        Ok(value)
                    })
                    .collect::<Result<_, CepError>>()?;
                Ok(json!({ "facts": facts }))
            },
        )
        .add(
            "workspace.remember",
            Meta::new(Scope::Write, "Saves a fact the user confirmed in the project's memory (`.agents/memory/<name>.md`). With `replaces`, that fact's file gets the new text; without, nothing is replaced and `similar` lists facts that may be about the same thing")
                // Memory outlives the chat: an MCP client must not write it unseen
                .no_mcp()
                .idempotent(false)
                .error(-32602, "invalid_params", "`fact` is empty or over 2000 characters")
                .error(-32002, "forbidden", "The folder is outside the caller's roots")
                .error(-32010, "memory_not_saved", "The fact file could not be written, or `replaces` names no live fact")
                .example(
                    json!({ "name": "test-command", "fact": "The tests run with npm run check.", "source": "Cluaiz App, chat 12" }),
                    json!({ "saved": "test-command", "path": "/project/.agents/memory/test-command.md", "replaced": [], "similar": [] }),
                ),
            |ctx: CallCtx, call: Call, p: SaveParams| async move {
                let workspace = scan(&ctx, &call, p.path.as_deref()).await?;
                memory::prepare(&p.name, &p.fact).map_err(|error| CepError::invalid_params(error, vec![json!({ "path": "fact", "message": "length" })], None))?;
                call.check_path(&memory::folder(&workspace))?;
                let replaces = p.replaces.as_deref().map(str::trim).filter(|r| !r.is_empty());
                let similar: Vec<String> = if replaces.is_none() {
                    memory::similar(&workspace, &p.name, &p.fact, memory::SIMILAR_SHOWN).iter().map(|item| item.name.clone()).collect()
                } else {
                    Vec::new()
                };
                let saved = memory::save(&workspace, &p.name, &p.fact, p.source.as_deref().unwrap_or("cep"), replaces)
                    .map_err(|error| CepError::unavailable("memory_not_saved", format!("The fact was not saved: {error}")))?;
                Ok(json!({ "saved": saved.name, "path": roots::display(&saved.path), "replaced": saved.replaced, "similar": similar }))
            },
        )
        .add(
            "workspace.forget",
            Meta::new(Scope::Write, "Deletes a fact of the project's memory (`.agents/memory/<name>.md`) the user wants gone")
                .no_mcp()
                .error(-32002, "forbidden", "The folder is outside the caller's roots")
                .error(-32004, "fact_not_found", "No live fact of this name")
                .example(json!({ "name": "test-command" }), json!({ "forgotten": "test-command", "path": "/project/.agents/memory/test-command.md" })),
            |ctx: CallCtx, call: Call, p: ForgetParams| async move {
                let workspace = scan(&ctx, &call, p.path.as_deref()).await?;
                call.check_path(&memory::folder(&workspace))?;
                let path = memory::forget(&workspace, &p.name).map_err(|error| CepError::not_found("fact_not_found", error))?;
                Ok(json!({ "forgotten": p.name, "path": roots::display(&path) }))
            },
        );

    registry.add(
        "workspace.get",
        Meta::new(Scope::Read, "Returns the current workspace directory; for a caller whose roots hold them, also the Cluaiz home (its CLUAIZ.md is read in every chat) and the default workspace (the agent files used with no project, in its `.agents/`)")
            .example(json!({}), json!({"path": "/project", "home": "C:/Users/me/.cluaiz", "default": "C:/Users/me/.cluaiz/workspace"})),
        |ctx: CallCtx, call: Call, _: NoParams| async move {
            let workspace = ctx.state.current_workspace_dir.read().await.clone();
            let path = roots::resolve(".", &workspace, false)?;
            call.check_path(&path)?;
            let mut result = json!({"path": roots::display(&path)});
            let env = cluaiz_core::EnvironmentManager::current();
            // Only for a caller that may read them: the home also holds the session token
            for (key, dir) in [("home", env.global_dir.clone()), ("default", env.default_workspace_dir())] {
                if call.principal.within_roots(&dir) {
                    result[key] = json!(roots::display(&dir));
                }
            }
            Ok(result)
        },
    );
    registry.add(
        "workspace.set",
        Meta::new(
            Scope::Write,
            "Changes the workspace to an existing directory",
        )
        .no_mcp()
        .error(-32602, "invalid_params", "The path is not a folder, is drive-relative / root-relative, or is the Cluaiz home (it holds the session token)")
        .error(-32004, "file_not_found", "The folder does not exist")
        .error(-32002, "forbidden", "The folder is outside the caller's roots (`data.needs: \"roots\"`)")
        .example(json!({"path": "/project"}), json!({"path": "/project"})),
        |ctx: CallCtx, call: Call, params: SetParams| async move {
            let workspace = ctx.state.current_workspace_dir.read().await.clone();
            let path = roots::resolve(&params.path, &workspace, false)?;
            call.check_tree(&path)?;
            call.check_write(&path)?;
            if !path.is_dir() {
                return Err(roots::invalid("path", "Workspace must be a directory"));
            }
            // The Cluaiz home holds the session token, settings and memory: tools that work in the
            // open folder (files, git, terminal) must not see it, so it is never opened as a project
            let home = &cluaiz_core::EnvironmentManager::current().local_dir;
            if cluaiz_agents::workspace::same_file(&path, home) {
                return Err(roots::invalid("path", "The Cluaiz home cannot be the workspace: it holds the session token and settings. Open a project folder"));
            }
            assign(&ctx, &path).await;
            Ok(json!({"path": roots::display(&path)}))
        },
    );
}

pub(super) async fn assign(ctx: &CallCtx, path: &std::path::Path) {
    // Keep the existing App/agent workspace owner; do not create a second workspace store.
    let mut workspace = ctx.state.current_workspace_dir.write().await;
    *workspace = path.to_path_buf();
    cluaiz_agents::ToolsEngine::set_workspace_dir(path.to_path_buf());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_primary_is_not_a_successful_empty_workspace() {
        let workspace = Workspace { memory_error: Some("primary unavailable".into()), ..Default::default() };
        assert!(available(workspace).is_err());
        assert!(available(Workspace::default()).is_ok());
    }
}
