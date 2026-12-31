<!-- name: Engine configuration reference
description: Every settings file in the config folder, its fields and defaults. -->

# Engine Configuration Reference

The Engine keeps its settings in JSON files in the config folder: `~/.cluaiz/config/`, or
`<CLUAIZ_HOME>/config/`. Missing fields take their defaults.

| File | What it holds | Change it with | Reference |
|---|---|---|---|
| `settings.json` | Load and speed settings, samplers, ONNX, media limits, chat memory, context runtime | `cluaiz config get/set/reset`, CEP `config.get` / `config.set` | below |
| `agent_files.json` | Which `CLUAIZ.md`, `AGENTS.md`, rules, skills and sources a chat gets | The file itself, CEP `config.set` section `agent_files` | [below](#agent_filesjson) |
| `permission.json` | Port, host, API auth and tokens, security mode, default models | `cluaiz permission`, `cluaiz token`, `cluaiz model set-chat/set-vector` | [permission.json](../engine/permission.md) |
| `hardware_profile.json` | The saved hardware probe (written by the Engine) | `cluaiz calibrate` | [hardware profile](../engine/system_control.md) |
| `vram_margins.json` | What models really took on this GPU (written by the Engine) | - | [two runtimes](../engine/dual_engine_architecture.md) |
| `model_registry.json` | Installed models | `cluaiz pull`, `cluaiz rm` | [model downloading](../get-started/model-downloading.md) |
| `tools_registry.json` | Installed skills, plugins and MCP servers | `cluaiz skill/plugin/mcp …` | [commands](../cmd/commands_reference.md) |

## `agent_files.json`

The agent files come from three places: the global `~/.cluaiz/CLUAIZ.md`, the Personal folder
`~/.cluaiz/workspace/.agents/`, and the open project's `.agents/`. This file says which of them a
chat gets. The Engine writes it with the defaults at its first start:

```json
{
  "global": { "instructions": "on", "room_pct": 50 },
  "personal": { "instructions": "no_project", "rules": "no_project", "skills": "always" },
  "project": { "instructions": "on", "rules": "on", "skills": "on" },
  "sources": { "project": "on", "personal": "no_project", "room_pct": 25, "listed": 20 },
  "skills": {},
  "projects": {}
}
```

| Field | Values | Meaning |
|---|---|---|
| `global.instructions` | `on`, `off` | `CLUAIZ.md` in every chat |
| `global.room_pct` | 0 to 100 | Share of the room for instruction files kept for `CLUAIZ.md`, so a long project file does not push it out |
| `personal.*` | `always`, `no_project`, `off` | `always`: in every chat; `no_project`: only in chats with no project |
| `project.*` | `on`, `off` | The open project's own files. Files of another project are never read |
| `sources.project` | `on`, `off` | The project's saved websites and external APIs (`<CLUAIZ_HOME>/workspace/<project folder>/sources/`) |
| `sources.personal` | `always`, `no_project`, `off` | Those of the Personal folder (`<CLUAIZ_HOME>/workspace/sources/`), as `personal.*` above |
| `sources.room_pct` | 0 to 100 | Share of the room for agent files that the list of sources may take in the prompt |
| `sources.listed` | 0 or more | Most pages of one website, or endpoints of one API, listed in the prompt; the model reads the rest with `read_item` |
| `skills.<name>` | `auto`, `named`, `off` | `auto` (a skill not listed here): used when it fits the message; `named`: only when the message names it |
| `projects.<id>` | `personal` (`on`, `off`), `skills` | What one project changes. The id is in `projects.list` |

Example: the `release` skill only when named, and no Personal skills in one project:

```json
{
  "skills": { "release": "named" },
  "projects": { "shop-6a0a31": { "personal": { "skills": "off" } } }
}
```

Fields left out keep their defaults, and an edit holds from the next message (the terminal agent
reads it when it starts). A file with a mistake is not used: the defaults apply, `workspace.index`
names the mistake in `problems`, and `config.set` refuses to write over it. The context setting
`project_files: "off"` turns all agent files off.

## `settings.json` sections

The schema is `ActiveUserSettings` in `engine/core/src/settings.rs`.

| Section | What it controls | Reference |
|---|---|---|
| `optimization` | GPU layers, context size, KV cache type, flash attention, context shifting, batches, threads, thinking budget | [load and speed settings](../engine/llm_optimization.md) |
| `samplers` | Default sampler values (llama.cpp names); a chat request's own values win | [chat completions](../api/inference/chat_completions.md) |
| `onnx` | ONNX Runtime settings for speech, TTS and vision encoders | [audio speech](../api/inference/audio_speech.md) |
| `media` | Size limits for images, audio, video and documents | [ingest](../api/inference/ingest.md) |
| `kv` | Saving each session's KV cache to disk: `enabled`, `max_disk_gb`, `max_age_days` | [KV cache reuse](../engine/prefix_caching_architecture.md) |
| `context` | How the prompt is shared between history, recall, notes and project files (for example `project_files`); a request's `context_policy` overrides single fields | [context](../api/cep/ai-inference/context/README.md) |
| `embeddings` | What is embedded for search, with which model and limits | [embeddings](../engine/embeddings.md) |
| `serving` | Requests answered at once (`slots`), the queue, and the chat model in its own process (`isolate_models`) | [many requests at once](../api/inference/chat_completions.md#many-requests-at-once) |
| `voice` | Voice calls and their background jobs | [voice calls](../api/cep/ai-inference/voice/README.md) |
| `auth` | API key storage and limits, access log, alerts, OpenID Connect sign-in; the owner only | [API key security](../engine/permission.md#api-key-security) |
| `ops` | `metrics_enabled` (`false`): `GET /metrics` answers; `usage_max_days` (`366`): longest range of `usage.get`; `backup_dir` (empty: `<CLUAIZ_HOME>/backups`): where `system.backup` writes, the owner only | [metrics](../api/system/metrics.md), [backup](../api/cep/system/system/system.backup.md) |
| `artifacts` | `keep_versions` (`20`): versions kept of one item, the newest included, `0` = all; `max_file_mb` (`25`): largest file | [artifacts](../api/cep/filesystem/artifacts/artifacts.save.md) |
| `delete` | `mode` (`bin`): what is deleted goes into the Recycle Bin or Trash; `permanent` removes it at once. A call can choose with its own `mode` | [fs.delete](../api/cep/filesystem/fs/fs.delete.md) |
| `telemetry_enabled`, `hardware_preset`, `storage_cleanup_policy` | Top-level switches | `cluaiz config list` |

Examples:

```bash
cluaiz config set optimization.n_gpu_layers 20
cluaiz config set optimization.custom_context_window 8192
cluaiz config set kv.max_disk_gb 10
cluaiz config reset
```

`auto` as a value clears an `optimization` field back to the planner's choice.
