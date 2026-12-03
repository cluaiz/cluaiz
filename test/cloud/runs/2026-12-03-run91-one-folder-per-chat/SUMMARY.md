# Run 91: one folder per chat, on the owner's real Engine home

Date: 2026-12-03. Machine: Windows 11 laptop (RTX 3050 4 GB). Engine debug build of this commit
(`cargo build -p cmd`), run on the owner's real home (`~/.cluaiz`, port 8000) with the owner's
permission ("server band karna pade to kar dena; test real karo, mere system me save ho").
Model: Qwen3 4B Q4_K_M.

## What changed

Everything of a chat is now in one folder, `~/.cluaiz/memory/chats/<chat>/`:
`chat.json`, `events.jsonl` (+ closed segments), `ledger.json`, `blobs/`, `kv/memory.*` (saved KV),
`checkpoints/` (agent). `kv_cache/chats/` and `sessions/` are gone; their files were moved in.

## Results (real home)

| Check | Result |
|---|---|
| Saved KV moved from `kv_cache/chats/` into chat folders at start (`kv.status`) | 16 chats, 1,264,515,903 bytes, now under `memory/chats/<chat>/kv/`; `kv_cache/` removed |
| Agent conversations moved from `sessions/` | 39 conversations moved (5 with checkpoints, into `checkpoints/`); `sessions/` removed; the original folder was copied first to `Documents/cluaiz-chat-backup-2026-12-03/sessions` |
| New chat through `/v1/chat/completions` (`session_id`) | `chat.json`, `events.jsonl`, `ledger.json`, `kv/memory.json`, `kv/memory.kv` (70 MB) in one folder |
| KV read back from the chat folder (switch to another chat and back) | log `Restored chat … from disk (1750 text tokens)`; first token 269 ms (1406 ms when the KV was not restored) |
| `memory.delete` | `saved_kv: true`, `folder_removed: true`; the chat folder is gone with its KV. First try answered `saved_kv: false` (the ledger removed the folder first); order fixed and checked again |
| New agent conversation (`cluaiz agent -p …`) and `--continue` | saved as `memory/chats/agent-<id>-<hash>/`; `--continue` loaded its 2 earlier messages |
| App's old chats imported (`chat.import_app`, from the backup copies; the original App folders were no longer in `~/.cluaiz`) | 44 chats, 203 messages, 0 mismatches; 44 listed by `memory.chats` |

Isolated home, port 8011, same build: `e2e.py chats`, `projects`, `stores` all passed; a blob is
stored in `memory/chats/<chat>/blobs/`, no shared `memory/blobs/` is made, and deleting the chat
removes it.

## Not checked

- After an Engine restart the saved KV was not restored (first token 1406 ms): the record's key
  did not match the new load. Present before this change; the KV itself is read from the new place
  (row above).
- The model wrote its tool call as text in the agent runs (Qwen3 4B); not related to storage.
