# Agents, MCP & Tools

<!-- Generated from the CEP registry by api/tests/cep_docs.rs; do not edit. -->

| Method | Scope | Runs as | Summary |
|---|---|---|---|
| [`agents.delete`](./agents/agents.delete.md) | write | sync | Deletes an agent: its AGENT.md, its conversation and the agents inside it |
| [`agents.get`](./agents/agents.get.md) | read | sync | One agent of a session: its AGENT.md fields and system prompt |
| [`agents.list`](./agents/agents.list.md) | read | sync | The agents of a session (or of an agent, for its own agents) |
| [`agents.run`](./agents/agents.run.md) | exec | sync | Sends an agent a message: it answers in its own conversation, with its AGENT.md as the system prompt after the organisation's and the session's rules; the run is recorded in the session |
| [`agents.set`](./agents/agents.set.md) | write | sync | Makes an agent in a session, or changes the fields sent; its conversation is a session inside the session |
| [`approvals.approve`](./approvals/approvals.approve.md) | admin | sync | Allows the waiting call; with remember chat, the tool also runs without asking in that chat for a while |
| [`approvals.list`](./approvals/approvals.list.md) | admin | sync | Approval requests waiting for the owner |
| [`approvals.reject`](./approvals/approvals.reject.md) | admin | sync | Refuses the waiting call |
| [`tools.cache`](./tools/tools.cache.md) | read | sync | Actual cache entries and byte counts for installed tools |
| [`tools.call`](./tools/tools.call.md) | exec | sync | Execute an installed tool using the existing ToolsEngine |
| [`tools.clear_cache`](./tools/tools.clear_cache.md) | write | sync | Remove cached files without uninstalling tools |
| [`tools.discover`](./tools/tools.discover.md) | read | sync | Dry-run the existing installed-tool matcher |
| [`tools.files`](./tools/tools.files.md) | read | sync | Files inside a tool package, with cache counts |
| [`tools.get_settings`](./tools/tools.get_settings.md) | read | sync | Read installed tool settings, and the values (such as API keys) it asks the user for, without their values |
| [`tools.install`](./tools/tools.install.md) | write | task | Install a registry tool and the tools it depends on; what the user's mode leaves open is asked through approvals; task result reports the actual outcome |
| [`tools.list`](./tools/tools.list.md) | read | sync | Installed tools with settings and known function schemas |
| [`tools.open_file`](./tools/tools.open_file.md) | read | sync | Ask the local file editor to open a tool file (owner only) |
| [`tools.read_file`](./tools/tools.read_file.md) | read | sync | Read a UTF-8 file inside an installed tool package |
| [`tools.set_settings`](./tools/tools.set_settings.md) | write | sync | Validate and save a tool settings patch |
| [`tools.uninstall`](./tools/tools.uninstall.md) | write | sync | Remove an installed tool and update its registry |
| [`tools.write_file`](./tools/tools.write_file.md) | write | sync | Write SKILL.md or package.json in an installed tool package (owner only) |
| [`work.cancel`](./work/work.cancel.md) | exec | sync | Stop a background job; `stop_confirmed` tells when its model has stopped |
| [`work.list`](./work/work.list.md) | read | sync | The background jobs of a chat, newest first: running ones with their step, ended ones with their result |
| [`work.start`](./work/work.start.md) | exec | sync | Give work to an agent of the chat, which does it in the background with the tools of the chat |
| [`work.status`](./work/work.status.md) | read | sync | Read a background job: its status, its answer, or the reason it failed |

All categories: [CEP reference](../README.md). Folder: `docs/api/cep/agents-tools/`.
