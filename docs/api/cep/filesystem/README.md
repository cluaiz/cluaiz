# Filesystem & Workspace

<!-- Generated from the CEP registry by api/tests/cep_docs.rs; do not edit. -->

| Method | Scope | Runs as | Summary |
|---|---|---|---|
| [`artifacts.delete`](./artifacts/artifacts.delete.md) | write | sync | Deletes an item with all its versions |
| [`artifacts.get`](./artifacts/artifacts.get.md) | read | sync | One item with its versions and its content; the owner on this machine also gets the path of the file |
| [`artifacts.list`](./artifacts/artifacts.list.md) | read | sync | The items of the caller and of the chats that were shared with them, newest content first, in pages |
| [`artifacts.restore`](./artifacts/artifacts.restore.md) | write | sync | Makes the content of an old version the newest version; the versions in between stay |
| [`artifacts.save`](./artifacts/artifacts.save.md) | write | sync | Saves something a chat made as an item of the caller: once per key and content, else as a new version or a new item |
| [`artifacts.separate`](./artifacts/artifacts.separate.md) | write | sync | Makes one version of an item an item of its own; the other versions stay |
| [`artifacts.update`](./artifacts/artifacts.update.md) | write | sync | Renames an item, or sets the caller's own star or pin on it |
| [`fs.choose_folder`](./fs/fs.choose_folder.md) | read | sync | Opens the host folder picker and returns the chosen folder; the workspace stays as it is |
| [`fs.copy`](./fs/fs.copy.md) | write | sync | Copies a file or directory between authorized paths |
| [`fs.delete`](./fs/fs.delete.md) | write | sync | Deletes a file or directory; a link is removed itself, never its target |
| [`fs.list`](./fs/fs.list.md) | read | sync | Lists directory entries, optionally recursively |
| [`fs.mkdir`](./fs/fs.mkdir.md) | write | sync | Creates a directory and missing parents |
| [`fs.pick_folder`](./fs/fs.pick_folder.md) | read | sync | Opens the host folder picker and selects the workspace |
| [`fs.read`](./fs/fs.read.md) | read | sync | Reads a UTF-8 file, or returns base64 for binary data |
| [`fs.rename`](./fs/fs.rename.md) | write | sync | Moves a file or directory between authorized paths; a link is moved itself |
| [`fs.write`](./fs/fs.write.md) | write | sync | Writes exactly one of text or data_base64 to a file |
| [`projects.create`](./projects/projects.create.md) | write | sync | Creates a project with its own folder: in the workspace, or in the organisation the caller works in |
| [`projects.get`](./projects/projects.get.md) | read | sync | One project by id |
| [`projects.groups`](./projects/projects.groups.md) | read | sync | The caller's groups of the Work page |
| [`projects.link`](./projects/projects.link.md) | write | sync | A folder as a project: the project that already has it, else a new linked project |
| [`projects.list`](./projects/projects.list.md) | read | sync | The caller's projects and those opened to them, newest change first. One that is locked now has no name or folder but `locked` and `locked_by` (`lock.open`). `homes`: the folders with agent files of their organisations, of the teams they are in and their own there; each is named like a project by its id, and `role` says what the caller may do in it |
| [`projects.open`](./projects/projects.open.md) | write | sync | Records that a project was opened (the IDE's recent folders) and returns it |
| [`projects.set_groups`](./projects/projects.set_groups.md) | write | sync | Saves the caller's groups of the Work page (the whole list) |
| [`projects.unlink`](./projects/projects.unlink.md) | write | sync | Takes a project out of the list; no file is deleted (its project.json is renamed) |
| [`projects.update`](./projects/projects.update.md) | write | sync | Renames a project, changes the app's fields or who may open it; names the revision it read |
| [`web.connect`](./web/web.connect.md) | write | sync | Save an API key for a project; the Engine sends it only to its origin, with its methods, after an approval |
| [`web.connections`](./web/web.connections.md) | read | sync | The names of a project's saved API keys, never the keys |
| [`web.crawl`](./web/web.crawl.md) | exec | sync | Find the pages of a website, a bounded number per call, with title, text and signals; no plugin is needed |
| [`web.disconnect`](./web/web.disconnect.md) | write | sync | Remove a project's saved API key |
| [`web.read`](./web/web.read.md) | exec | sync | Read one web page as Markdown or text to keep a copy, or learn that it did not change; no plugin is needed |
| [`web.request`](./web/web.request.md) | exec | sync | Call an external API; a write, and any call with a saved key, asks the user first. No plugin is needed |
| [`workspace.forget`](./workspace/workspace.forget.md) | write | sync | Deletes a fact of the project's memory (`.agents/memory/<name>.md`) the user wants gone |
| [`workspace.get`](./workspace/workspace.get.md) | read | sync | Returns the current workspace directory; for a caller whose roots hold them, also the Cluaiz home (its CLUAIZ.md is read in every chat) and the default workspace (the agent files used with no project, in its `.agents/`) |
| [`workspace.index`](./workspace/workspace.index.md) | read | sync | A project's agent files: AGENTS.md instructions, rules with their trigger, skills, memory facts and kept agents, with name and description, and its sources (saved websites and external APIs) |
| [`workspace.item`](./workspace/workspace.item.md) | read | sync | The text of one rule, skill, memory fact, instruction file, saved web page or external API of a project, without its front matter |
| [`workspace.memory`](./workspace/workspace.memory.md) | read | sync | A project's memory facts (`.agents/memory/`), live and replaced, with their text |
| [`workspace.remember`](./workspace/workspace.remember.md) | write | sync | Saves a fact the user confirmed in the project's memory (`.agents/memory/<name>.md`). With `replaces`, that fact's file gets the new text; without, nothing is replaced and `similar` lists facts that may be about the same thing |
| [`workspace.set`](./workspace/workspace.set.md) | write | sync | Changes the workspace to an existing directory |

All categories: [CEP reference](../README.md). Folder: `docs/api/cep/filesystem/`.
