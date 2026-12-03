# Run 93: chat -> session rename and legacy code removed

Date: 2026-12-03. Engine debug build of `e0930ffc` (`cargo build -p cmd`). Steps 1 and 2 of
`.agent/plans/2026-12-03-memory-sessions-orgs-activity.md`.

## What changed

- `794c04c7`: legacy code gone: moving old agent sessions and `agent-…` folders, moving
  `kv_cache/chats`, reading the old shared `memory/blobs/`, the `registry.yaml` migration,
  `chat.import_app` (method, page, openrpc).
- `e0930ffc`: the storage unit is a session everywhere: `memory/sessions/<id>/session.json`, events
  carry `session`, `SessionHeader`, `session_dir`, `list_sessions`, `delete_session`, SQL tables
  `cluaiz_sessions` with `session_id`, MongoDB `cluaiz_sessions`, CEP `sessions.*` (17 methods;
  `memory.chats` is `sessions.list`), `storage.session_config`, storage rule level `session`, docs
  pages under `docs/api/cep/ai-inference/sessions/`. `grep` for `chat_dir`, `ChatHeader`,
  `memory/chats`, `memory.chats`, `migrate_old`, `cluaiz_chats`, `list_chats`, `delete_chat` in code
  and docs: no match.

## Results

| Check | Result |
|---|---|
| `cargo test -p cluaiz-agents --lib memory` | 44 passed |
| `cargo test -p cluaiz-core --lib` | 68 passed |
| Full `cluaiz-agents` lib suite | 210 passed, 2 failed: `terminal_runner` timeout (fails before too) and `outbox` conformance, which passes alone (44/44) and fails only under the full parallel suite |
| Isolated e2e (port 8011): `chats`, `projects`, `stores` parts | all passed, with the new names |
| CEP docs front matter and `openrpc.json` against the running Engine | 133 files, 0 differ |
| Owner's home: `scripts/move_chats_to_sessions.py` (backup first) | 73 folders, 785 event lines moved, 0 lines left with a `chat` field; backup in `<home>-memory-backup-20261203-111005` |
| Owner's home after the move | `sessions.list` 73; a 41-message App session read back; agent session header `source: cli` |
| New 2-turn chat (Qwen3 4B) | `session.json`, `events.jsonl`, `ledger.json`, `kv/memory.kv`; turn 2 first token 248 ms |
| `cluaiz agent --continue` | answered from the moved session |

`scripts/sessions_report.py` wrote `~/.cluaiz/memory/SESSIONS-REPORT.md`: 74 sessions, every
folder with `session.json`, `events.jsonl` and at least one message.

## Not done yet (next steps of the plan)

The KV feature keeps its name (`chat_memory`, `ChatMemorySettings`, `kv.status` lists `chats`); the
App still calls `memory.*` until the App side changes.
