<!-- name: agents/src
description: Source map of the cluaiz-agents crate: tool logic, turn lifecycle, chat memory store and the project's .agents/ files. -->

# Agents crate source (`agents/src/`)

Project metadata uses the configured record primary while retaining `.agents/project.json`.
The Automation host reuses `workspace::project_id` for the same registered id or
workspace-root stem; the existing project lock protects that scope lookup.
On a second home without a local project folder, a dedicated project's id supplies
its local folder name; an existing local folder is located by id. Database failures
return errors, and unlink retracts the record while keeping user files and archived
metadata. These reads do not import old project files into a database.
The first database read on a home writes a native metadata copy as its folder
locator, using a suffix for an occupied folder. It does not rewrite the database
or copy the project's user files. One process-local lock covers each complete
project operation, including lookup, rename, record write and native publication.
Memory scans, save and forget use that same lock; after a rename they resolve the
current project folder before accessing facts. Helpers called under the lock do
not acquire it again. This serializes requests within one Engine, rather than
trying to coordinate separate processes or add a backend transaction protocol.

Confirmed project facts retain their Markdown files and send the same text to the
configured record primary and replicas. Database-primary reads replace the native
fact index; unreadable records return an error rather than local facts. Registered
projects use their id even when linked below a repository root. Unregistered
folders use the existing session-stem helper on the workspace root. Rules,
skills and instructions continue to come from their existing files.
Creating a fact whose name already exists returns `already exists`. Editing needs
the explicit `replaces` name. Refresh keeps linked projects' private agent folder.
It also keeps the original Cluaiz-home boundary, so a default workspace inside a
Git checkout does not move its facts into that checkout on refresh.

Record destinations are written before the native copy. A later replica or file
error can leave the primary written; retry or inspect that primary before another
edit. The existing outbox handles unavailable destinations; this adds no queue.

Where each part of the `cluaiz-agents` crate lives: tool logic (skills, plugins, MCP, registry), the agent
turn, chat memory and the project's `.agents/` files. Decisions, tests and open items for the whole crate
are in [`../README.md`](../README.md); folders with their own README are linked below.

![One agent turn: the message, tool search, schemas, the model, and for each tool call the approval, the run and the result going back to the model](../../docs/assets/engine/agent-turn.png)

## Modules

Offline storage copies use workspace/record_copy.rs to find the local project roots.
When restoring project facts, private facts belong under the linked project home.
A public fact must remain visible after a switch. If a private fact would hide it,
resolve the naming conflict and rerun the copy with other writers stopped.

When an organisation is removed, `workspace/org_end.rs` gives each of its projects back to the Personal of its
owner, with what lies in it. It changes no file of a user.

`ToolsEngine::registry` (CLI startup) and `set_workspace_dir` (API startup)
register the core prompt-override callback. It uses the existing record primary,
replicas and outbox; core retains prompt parsing, history and native copies.
The bridge is `memory/prompt_overrides.rs`.

| Subsystem | Folder | Responsibility |
| :--- | :--- | :--- |
| **Facade** | [`lib.rs`](./lib.rs) | `ToolsEngine` public facade used by the API and the CLI. |
| **Agent turn** | [`turn.rs`](./turn.rs) | One agent turn for every front end (API chat streaming and not, terminal agent), through the `Agent` trait (how the model is asked, which tools exist, how a call is approved, where the user sees it). The model answers; tool calls run and their results join the conversation; it answers again. Ends with an answer without calls, a call the client runs itself, a stop, or the step limit. Repeat guard (`Repeats`): a call with the same name and arguments (canonical JSON) as an earlier one since the last new call is not run; the second gets the earlier result with `agent.call_repeated`, the third ends the steps like the step limit (run 77). At the step or repeat limit a front end can ready one last answer without tools (`Agent::prepare_final_answer`, managed prompt `agent.final_answer`); `run` generates it, and an answer without calls is the turn's answer (the API and the terminal agent, run 73). The default is no final answer. An unusable answer (a call that cannot be read, or only thinking) is not run: the model is told what was wrong and answers again, at most `MOST_CORRECTIONS` times in a row. |
| **Tool search** | [`tool_search.rs`](./tool_search.rs) | Matches a message to the installed tools (whole words), builds the short tool cards, and runs `load_tool`, `unload_tool`, `find_tools`. `load_tool` with a function's name instead of a tool id (`web-crawl` for `web_crawl`; case and `-` / `_` ignored) loads the one tool that has that function, with only that function, and says so in its answer; when two tools have it, it is refused as before (`a_function_name_finds_the_one_tool_that_has_it`); when the tool lists the name (for an MCP server that never listed its own, from `expose`) but does not offer it once loaded, the answer says so instead of "Loaded" (`a_load_by_function_name_sends_only_that_function_and_says_why`). `load` is split into `pick` (which tool), the compile, and `assemble` (the answer), so the last two are tested without a registry. A load that gives nothing to call (a skill) says so before the instructions and as its last line (`tools.guidance_only`): Llama 3.2 3B and Qwen3 4B called a loaded skill by its name, and with the same text in the system prompt they answered. Why: phi-4-mini sent `load_tool {"id":"web-crawl"}` in Run 163 (case 894), was refused, and went on with the wrong function. |
| **Prompt compiler** | [`prompt_compiler.rs`](./prompt_compiler.rs) | Turns the loaded tools into the function schemas the model sees, within a size budget (the ones that fit the message first), and maps a called function back to its tool. |
| **Permissions** | [`permissions.rs`](./permissions.rs) | The permission types a tool's `package.json` may list, which are sensitive, the user's choices (`config/tool_permissions.json`) and the approval tags. See [docs/engine/tools.md](../../docs/engine/tools.md). |
| **Tool settings** | [`tool_env.rs`](./tool_env.rs) | The values a tool names in `env` (API keys, addresses): the system environment first, then the value saved in `config/tool_settings.json`. Values given for one call (`tools.call` `settings`, an automation's `tool` step) come before both, only inside `for_call` / `for_call_sync`. A tool's program gets only these and the system basics (`execution/environment.rs`). |
| **Memory** | [`memory/`](./memory/) | Chat event store and notes (`proposed`, `confirmed`, `moved`, …). |
| **Execution** | [`execution/`](./execution/) | Command execution: approval policy (destructive commands are always refused), the terminal runner, and OS confinement of commands, MCP servers and native plugins ([README](./execution/README.md)). |
| **Windows job** | [`job.rs`](./job.rs) | A Windows job object: ends a command or an MCP server with all it started, also when a process between them has ended. A no-op elsewhere. |
| **Registry** | [`registry/`](./registry/) | Manages `tools_registry.json` (kept in RAM; JSON only, no `.bin` cache). Auto-probes `~/.cluaiz/tools/`. |
| **Installer** | [`installer/`](./installer/) | Downloads, caches, installs, and uninstalls packages from Cluaiz Tools. `plan.rs` builds the install plan first: the tool, its dependencies (`required`, `recommended`, `optional`) and their permissions, each installed, asked or only suggested by the user's agent mode. |
| **Workspace** | [`workspace/`](./workspace/) | A project's agent files, as `config/agent_files.json` says: the home's `CLUAIZ.md`, `AGENTS.md` (`.agents/`, folder files), and `rules/`, `skills/` of each `.agents/` (or `.agent/`) folder up to the repository root and the Personal folder `<CLUAIZ_HOME>/workspace/.agents/` (the Cluaiz home and its default workspace are their own root: a home inside a repository never reads that repository's files, `agent_folders` in `mod.rs`), with name, description and rule trigger, and the project's memory (`.agents/memory/*.md`, facts saved with `remember` after the user confirms; a newer fact on the same subject rewrites that fact in place). Facts use their database primary when configured; other items still use files. One index, rebuilt each time; `matching.rs` finds the items that fit a message (the `tool_search` matcher) or a file (glob rules). Used by the terminal agent and by the API chat (setting `project_files`). **Sources** (`sources.rs`, `source_text.rs`): websites and external APIs the user saved, `<project folder in the workspace>/sources/websites/<name>/` (`source.json`, `pages/<page>.md`) and `sources/apis/<name>/source.json`; the Personal ones in `<CLUAIZ_HOME>/workspace/sources/`. They sit beside `.agents/` and not in it, because `.agents/` tells an agent how to work and a source only informs: a skill's text reaches the model under "Follow them", which a website's text must never do. The prompt lists them under their own heading within `sources.room_pct` of the workspace's room, `read_item` reads one (`<website>/<page>`, an API by its name, `sources` for all, `<name>/from <n>` for the rest of a long list, 100 lines at a time). A record is not trusted: names and titles are cut to one line without markup, a page's file must be a plain `.md` name, links out of the folder, records over 1 MB and pages over 256 KB are refused, and a record that cannot be read is in `problems` without its content. A chat gets those of the registered project whose files are in its folder, and only for the local owner or a member of the project's organisation (`may_read`). `source_call.rs` is the `http_request` function a chat gets for these APIs when the plugin of that name is not installed: `may_call` allows only a saved address, method and connection. Tests: `test_sources.rs`, `test_source_text.rs`, `test_source_read.rs`, `test_source_call.rs`, `test_project_sources.rs` (files and database primary). **Organisations** (`homes.rs`): the folders of an organisation, of its teams and of one user in it have `.agents/` like a project and are given in the form of one, with their own ids (`org_…`, `team_…`, `org_….u_…`); `layers` is what a chat of the organisation reads, `role` who may change it ([memory/README.md](./memory/README.md#organisations-and-teams)). **Agents** (`AgentFile`): `.agents/agents/<id>/AGENT.md`; the folder is the id, `name` is any text. **Projects** (`projects.rs`): one folder each in `<CLUAIZ_HOME>/workspace/` with `.agents/project.json` (id that never changes, name, `dedicated` or `linked` with a `path`, revision, the app's own fields); the list is read from the configured primary (native JSON for files); a project of an organisation is in `organisations/<org id>/projects/`, and a new one has its id as folder name, so a new name moves nothing; a project of Personal from before 0.5.0 keeps its folder; removing renames `project.json` to `project.removed.json`, so no file of the user is deleted. A chat request that names a project runs in it for that request only (`ToolsEngine::in_project`, a task-local scope, and `InProject` for streamed answers): `workspace_dir()` is the project's folder and a linked project's own `.agents/` is the nearest agent folder, so two chats in two projects at once never see each other's files (`two_chats_in_two_linked_projects_at_once_each_see_their_own_project`). Files: `mod.rs` (the index: `Kind`, `Trigger`, `Item`), `instructions.rs` (the AGENTS.md files, with `CLAUDE.md` / `GEMINI.md` as alternatives, sharing one 8,000-character budget that the nearest files take first), `prompt.rs` (the workspace in the system prompt within `budget_for(n_ctx)`: instructions, then an index of rules, skills and facts the model reads with `read_item`, then the sources), `matching.rs`, `memory.rs`, `projects.rs`, `tests.rs`, `test_projects_primary.rs`, `test_memory_primary.rs`, `test_project_concurrency.rs`, `test_project_memory_concurrency.rs`. |
| **Artifacts** | [`workspace/artifacts/`](./workspace/artifacts/README.md) | What the AI made (pages, documents, pictures), one folder each in `workspace/.artifact/`, each item for its owner, with versions; methods `artifacts.*` |
| **Skills** | [`skills/`](./skills/) | `parser.rs`: a `SKILL.md`'s YAML front matter (`SkillMetadata`) and instruction body (`ParsedSkill`). `instructions.rs`: the parsed instructions of each enabled skill, shared in RAM (`SkillInstructions::shared`, `get`). Which skills a request gets is decided in `tool_search.rs`. |
| **Plugins** | [`plugins/`](./plugins/) | Parses `package.json`. A `.wasm` plugin runs inside the Engine, closed in, with memory and instruction limits; any other runs as a child process, confined by the OS sandbox where it is enabled (`plugins/executor.rs:60-65`, `execution/os_sandbox.rs`). |
| **MCP** | [`mcp/`](./mcp/README.md) | MCP client: long-lived server processes, timeouts, idle stop, crash backoff ([README](./mcp/README.md)). |
| **Lifecycle** | [`lifecycle/`](./lifecycle/) | `session_map.rs`: the tools bound to each chat (`SESSION_TOOL_REGISTRY`) with their turns (`-1` always, `0` this answer, `N` answers); a loaded tool not used for `IDLE_TURNS` (3) answers is unloaded unless its manifest sets `default_turns`. `duration.rs`: counts the turns down after each answer. `ledger.rs`: what the Engine added to each turn (tool hints, calls, results), so the next request renders earlier turns exactly as the model saw them and the KV cache is reused; saved append-only in `ledger.jsonl` (only the change per turn, a snapshot when the file passes 8 MiB and twice its last snapshot; turns are shared `Arc`s, so a request's copy costs pointers). `grants.rs`: "allow this tool for this chat" after an approval with `remember: "chat"` (60 minutes by default, 24 hours at most), kept as `grant` events in the chat's log so they come back after a restart. |
| **Telemetry** | [`telemetry/`](./telemetry/) | `context_tracker.rs`: the context breakdown of a request (system prompt, tools, messages, answer) for a model and chat. For a provider model (`<provider>/<model>`) both limits are the context size its chat route uses (providers.json, else the default), not the locally loaded model's context; before, a cloud chat showed the local model's loaded size. `types.rs`: the breakdown shapes; `apply_measured` replaces the character estimates with the engine's measured `n_ctx` and `n_tokens`, keeping the system and tool shares inside that total. |

## Files on disk (`~/.cluaiz/`)

```
~/.cluaiz/
├── config/
│   ├── model_registry.json              <── Master record for GGUF & ONNX models
│   └── tools_registry.json              <── Master record for all installed tools (JSON only)
└── tools/                               <── Master Tools domain folder
    ├── skills/                          <── Installed skills
    │   └── <skill-id>/SKILL.md
    ├── plugins/                         <── Installed plugin programs
    │   └── <plugin-id>/<program> & package.json
    └── mcp/                             <── Installed MCP Servers
        └── <server-id>/package.json
```

`Projects::native_records` snapshots native project metadata independently of
storage routing and omits removed projects. `merge_native` checks id/kind/path
and organisation, preserves exact JSON bytes, and reuses the folder of an
existing active or removed id. Import from another store is an explicit restore;
it keeps a matching removed folder's user files and writes active metadata there.
It does not copy working files, rename a matched folder, or write replicas.
The whole operation holds the project lock; other processes must be stopped.

Run128 passed the whole agents release gate three times: 287 library and 11
integration tests per round, zero failures and six existing ignored tests.
The [memory benchmark](../../test/benchmarks/memory-and-storage.md) retains the earlier failed gate and its resolution.

## Workspace pending

| Item | Current behavior | Next step |
|---|---|---|
| Separate Engines editing the same project on one database | Last write wins; locks coordinate requests within one Engine only | No database version-check code in this change |
| `load_tool` when an MCP server does not start | The compile gets no functions, so a load by function name answers that the tool "does not offer it now" (and a load by id "has nothing to load"); the real cause (missing setting, crash, Node not found) is only in the server log | Pass the start error from `ToolPromptCompiler::compile_tools` into the answer |

Automation project operations retain the existing Projects lock while locating the
current physical folder and completing native I/O. Local project.json identifies
this machine's folder; it does not replace database-primary data. A registered ID
continues to identify the same project after its dedicated folder is renamed.

A project saves its `owner` and `org_id` when it is made: the caller, and the organisation the caller
has open. Automations, runs, connections and project memory have no organisation of their own to go
wrong: `workspace::project_org` reads the project's. So nothing in a project changes place when
somebody opens another organisation; that choice only says where a new project or chat goes, and a chat
made in a project goes to the project's organisation when its user is in it (`workspace::org_for_new`).
While the database is away `project_org` reads this machine's `project.json`; a project made then has no
`org_id` and is in its owner's Personal. Test: `an_automation_stays_in_its_projects_organisation`
(automation/host).

Who may open, change or manage a thing is decided in one place, `memory::directory::role`: the owner; the
owner and admins of its organisation; those it is shared with (named members while they
are in the organisation, or the whole organisation). A chat in its owner's Personal is open to all it names. A project is closed until its owner or an admin opens it, to listed people of its
organisation or to all of it; being listed counts only while in the organisation. A run and an automation
ask their project. A chat asks more (`directory::access`): one outside a project is closed to the admins
too, unless it is shared; one in a project is open to them, and shared with the organisation it is for
those who may open the project. An answer that a caller may not open something says the same as one that
does not exist. The machine's own
user also reaches what would be lost: an unknown project, a thing whose owner has no record, or whose
organisation is gone. A folder that already is somebody else's project is refused by `projects.link` without
its name or id. Tests: `test_who_may_open_a_session` (`directory.rs`), `a_folder_of_somebody_elses_project_says_nothing_of_it`
(api), `a_run_is_only_for_those_who_may_open_its_project` (automation/host).
