## Cluaiz Engine 0.4.0

**[Full release notes, every commit](https://github.com/cluaiz/cluaiz/blob/v0.4.0/.github/release-notes.md)** · [Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [All commits](https://github.com/cluaiz/cluaiz/compare/v0.3.0...v0.4.0)

### New
- **Voice calls:** `voice.*` runs a spoken conversation inside a chat, with turns, interruption and sentence-by-sentence speech; `work.*` hands longer tasks to background jobs.
- **Artifacts:** pages, documents and pictures made in a chat are kept as files, each for the person who made it, with versions, stars and pins (`artifacts.*`); `sessions.files` lists the files sent in each chat.
- **Websites and APIs:** `web.*` finds and reads the pages of a site, keeps the API keys of a project and calls its APIs without a plugin.
- **Commands with a terminal:** `system.exec` can start a command as a task with live output, and `system.terminal_input` sends it keys: an answer to a question, Enter, Ctrl+C.
- **Exact approval:** an HTTP or database write is approved for that one request, in chat, CEP and automations.
- **Automation steps:** read documents, make embeddings and speech, transcribe audio, start automations in other projects, and reach only the network hosts an automation names.
- **Model in its own process:** with `serving.isolate_models`, a crash of the chat model or the graphics driver leaves the server running.
- **Storage and deleting:** `storage.usage` shows what fills the disk; models, files, artifacts, chats, tools and automations go into the Recycle Bin or Trash, or permanently, as the setting `delete.mode` or the call says.
- **Instructions:** `CLUAIZ.md` holds what every chat should know, and `agent_files.json` says which project files a chat gets.
- **Automation model steps:** a model step can use a chat, attached files and tools.
- **For developers:** `sessions.list` filters by parent and kind, `tools.call` takes setting values for one call, plugins sign in with HTTP Basic and upload project files that were approved, and an extension sets the CORS headers of its own routes.

### Updated
- **API keys:** with login on, an API key can no longer change the sign-in settings; login can be switched alone without touching the keys, and `config.get` shows keys by name and hint only.
- **Many users:** a long prompt is read in pieces between the answers of the others, and a short request leaves the saved context of a chat in place.
- **Speech:** transcripts continue while the audio grows, and spoken words come with their times.
- **Cloud providers:** rate limits and full contexts are told apart, and the wait a provider names is followed.
- **Several people on one Engine:** notes, projects and automations answer only for those who may open them; a note, a chat message, an artifact version and an automation run name who made or started them.
- **Automations:** `automations.*` works on the project it names, and a project's tool automations are offered to its own chats.
- **Stop:** ends the wait for an approval, a tool or a provider at once, and on Windows every process a command started.

### Fixed
- **Stability:** an error inside llama.cpp while sampling, decoding, reading an image or sound, saving a state or unloading ends that request, and the server goes on.
- **Answers:** a decode that fails in the middle of an answer is reported as an error instead of a short answer.
- **Thinking models:** a tool call opened inside the thinking works, and the thinking budget stops counting where the thinking ends.
- **Speech beside chat:** a loaded chat model and a speech model no longer wait for each other.
- **Interrupted turns:** the tool work done before an error stays in the chat, and a retry goes on from it.
- **Remember:** "remember this" is kept as a note also when the message fits an installed tool.
- **Questions about a picture:** the answer no longer comes back empty when the model calls a tool for it.
- **Linux sandbox:** commands get their own temporary folder and do not see the sockets of the desktop session or of containers.
- **Storage:** queued messages and session headers stay complete when several writers work at once.
- **OpenAI clients:** a stream loop that reads `choices[0]` of every chunk works unchanged, and `/v1/audio/speech` takes `response_format: "wav"` and answers with the WAV file.
- **English speech:** words such as "one", "hundred", "truck" and "love" have their full vowel, and joined words ("forty-two", "p.m.", "lamp's", a typographic apostrophe) are said as words.
- **`cluaiz run`:** the markup of a tool call no longer appears in the answer.
- **Server and command together:** both may save into one home at the same moment, and no record is lost.
- **Damaged records:** a saved record that cannot be read no longer stops a list; it stays as it is, and `system.info` names it.

### Removed
- **Workflow files:** `.agents/workflows/` and its `/<name>` commands; a written procedure is a skill now (`.agents/skills/<name>/SKILL.md`). `workspace.index` has no `workflows` list any more.

### Upgrading from 0.3.0
- **Files of the Cluaiz home:** API keys, company sign-ins, MCP clients and automations open `workspace` and `models`, and read `tools` and `CLUAIZ.md`. Chats, users, settings and storage are reached with their own methods (`sessions.*`, `users.*`, `config.*`, `storage.*`). The owner's access is unchanged.
- **Owner only:** the sign-in settings, the approval mode, the sandbox, `ops.backup_dir`, the permissions of a tool and `tools.write_file`.
- **Automations and project records:** with an API key, change them with `automations.*` and `projects.*`, not as files.
- **Notes and projects:** `notes.*` and `projects.*` answer with what the user of the key may open. Those saved without a name belong to the owner of the Engine.
- **Folders of an automation:** one that was allowed the whole Cluaiz home needs the inner folders it works in named in its permissions.

### Upgrading from 0.2.0
- **API keys:** make a new key for each client with `cluaiz token create`, then restart the Engine. The App on the same computer connects as before.
- **Login:** stays as it was, on or off.
- **Carried over:** notes, prompts, context settings and installed models.
- **If you had API keys, set again:** the other settings of `permission.json`, such as the port and the listen address (`api_host`); your old values are in `permission.json.broken`. With a listen address of your own, start the first time with `CLUAIZ_HOST=<address>`.
- **Chats:** start new; the old chat files stay in the Cluaiz home.

Found a bug? Open an issue with the output of `cluaiz --version` and `cluaiz status`.

## Install

**Linux and macOS**

```sh
curl -fsSL https://cluaiz.com/install.sh | bash
```

**Windows** (Command Prompt or PowerShell)

```powershell
powershell -c "irm https://cluaiz.com/install.ps1 | iex"
```

The installer picks the files for your machine and checks them against `SHA256SUMS.txt`.

## Files

| File | Who needs it |
|---|---|
| `cluaiz-<version>-<os>.zip` / `.tar.gz` | Everyone. The CLI, API and engine; runs every model on the CPU and picks the best CPU code for your processor. |
| `…-llama-cuda13` + `…-cudart13` + `…-onnx-cuda13` | NVIDIA RTX 30 / 40 / 50 with a CUDA 13 driver (580+); RTX 20 and other Turing GPUs with a driver for CUDA 13.4 or newer. |
| `…-llama-cuda12` + `…-cudart12` + `…-onnx-cuda12` | Other NVIDIA GPUs (GTX 900 / 10 series, Turing on an older driver). |
| `…-llama-vulkan` | AMD, Intel Arc and other GPUs with a Vulkan driver (GGUF models). |

`llama-*` files are the GPU drivers for GGUF models, `onnx-*` for ONNX models (speech, transcription). The NVIDIA cuDNN library that `onnx-cuda*` needs is downloaded by the engine from NVIDIA on first use.

To install by hand, unpack the core and the GPU files into the same folder. A GPU driver whose GPU or NVIDIA / AMD driver is missing is skipped, and models run on the CPU.
