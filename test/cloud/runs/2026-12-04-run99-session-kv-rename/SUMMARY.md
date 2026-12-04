# Run 99: the saved KV feature named `session_kv` (was `chat_memory`)

Date: 2026-12-04. Machine: Windows 11 laptop, debug build (`cargo build -p cmd`), model Qwen3-4B
Q4_K_M (local), isolated `CLUAIZ_HOME` on port 8011.

## What changed (one rename, no old names kept)

| Before | Now |
| --- | --- |
| `settings.json` key `chat_memory` | `session_kv` (`cluaiz config set session_kv.max_disk_gb 10`) |
| `cluaiz_core::ChatMemorySettings` | `SessionKvSettings` |
| `engine/runtime/src/chat_memory.rs`, `ChatMemoryRecord`, `ChatMemoryUsage` | `session_kv.rs`, `SessionKvRecord`, `SessionKvUsage` |
| record field `chat_id` (in `kv/memory.json`) | `session_id` |
| `EngineHost::save_chat_memory` | `save_session_kv` |
| CEP `kv.status` result `chats[].chat_id` | `sessions[].session_id` |
| CEP `kv.delete` param and result `chat_id` | `session_id` |
| log tag `[ChatMemory]` | `[SessionKv]` |

The CEP `config` section stays `kv`. A home written before has `chat_memory` in `settings.json` and
`chat_id` in each `kv/memory.json`; those move with the one-off data script (no reader for the old
names in the Engine). An old record is not restored (the history is processed again) and is not
listed by `kv.status` until it is moved. The App's `chatMemory.api.ts` still sends `chat_id` and
reads `chats` (App work).

Also removed: a test in the old file that called a function (`stem`) that no longer existed.

## Results

| Test | Result |
| --- | --- |
| `scripts/e2e_session_kv.py save`: `config.set kv`, two turns of one session, `kv.status` | `settings.json` has `session_kv` and no `chat_memory`; `kv.status` lists the session as `sessions[].session_id`; `kv/memory.kv` in the session's folder. 4 PASS (`save.out`) |
| Server restarted, `restore`: one more turn | log `[SessionKv] Restored the KV of session s_kv_rename from disk (691 text tokens)`; answer "teal" (from the first turn). 1 PASS (`restore.out`, `serve_session_kv.log`) |
| `delete`: `kv.delete {session_id}`, then `{chat_id}` | deleted true; the old param refused (`unknown field chat_id`); no longer listed. 3 PASS (`delete.out`) |
| `cargo test -p cluaiz-core --lib settings` | 10 passed |
| `python docs/tools/check_docs.py` | 321 pages, 0 problems |

The CEP reference pages of `kv.*` and `openrpc.json` were edited by hand (same sorted shape as the
generator). The generator (`CEP_DOCS_WRITE=1 cargo test -p cluaiz-api --test cep_docs`) was run in a
debug build, but it wrote `jsonrpc` / `id` in another key order on all 148 pages, so its output was
not kept; the release-build check was not run.
