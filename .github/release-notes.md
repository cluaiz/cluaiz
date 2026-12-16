## Cluaiz Engine 0.3.0 (beta)

The first beta after the 0.2.0 alpha: **240 commits** from [`8d9fc6bf`](https://github.com/cluaiz/cluaiz/commit/8d9fc6bf) (2026-12-01) to [`42e8a4de`](https://github.com/cluaiz/cluaiz/commit/42e8a4de) (2026-12-16). Every commit is listed below; click a hash to open it on GitHub.

[Changelog](https://github.com/cluaiz/cluaiz/blob/main/CHANGELOG.md) · [Compare v0.2.0...v0.3.0](https://github.com/cluaiz/cluaiz/compare/v0.2.0...v0.3.0)

### At a glance

| Kind | Commits |
|---|---:|
| New features | 62 |
| Fixes | 55 |
| Refactors, build, CI and cleanup | 40 |
| Docs | 34 |
| Tests | 49 |
| **Total** | **240** |

### Areas

| Area | New | Fixed | Updated |
|---|---:|---:|---:|
| [Memory, sessions and storage](#memory-sessions-and-storage) | 40 | 14 | 7 |
| [Serving and many users](#serving-and-many-users) | 4 | 1 | 1 |
| [OS sandbox and security](#os-sandbox-and-security) | 2 | 3 | 4 |
| [Model loading and planner](#model-loading-and-planner) | 0 | 7 | 2 |
| [Hardware detection](#hardware-detection) | 0 | 1 | 0 |
| [Chat, tool calls and structured output](#chat-tool-calls-and-structured-output) | 0 | 3 | 3 |
| [Agents and automation](#agents-and-automation) | 6 | 12 | 7 |
| [API and CEP](#api-and-cep) | 5 | 4 | 1 |
| [Speech, vision, documents and cloud providers](#speech-vision-documents-and-cloud-providers) | 1 | 2 | 2 |
| [CLI, logs and installer](#cli-logs-and-installer) | 4 | 7 | 10 |
| [Build, CI and cleanup](#build-ci-and-cleanup) | 0 | 1 | 3 |
| [Docs](#docs) | | | 34 |
| [Tests](#tests) | | | 49 |

### Memory, sessions and storage

**New**

- Paged chat reads, chat headers and chat list in the event store · [`95a06e68`](https://github.com/cluaiz/cluaiz/commit/95a06e68) · 2026-12-03
- Client event ids stored once, put_events for copies, flat-cost first append · [`0450c5ba`](https://github.com/cluaiz/cluaiz/commit/0450c5ba) · 2026-12-03
- Chat stores (SQL, document, plugin, object blobs), mirror and outbox, storage rules, App message view, projects and per-request project scope · [`edb0454b`](https://github.com/cluaiz/cluaiz/commit/edb0454b) · 2026-12-03
- One folder per chat: blobs, saved KV and agent conversations with checkpoints move into memory/chats/<chat>; old kv_cache and sessions moved in; run 91 · [`4731f013`](https://github.com/cluaiz/cluaiz/commit/4731f013) · 2026-12-03
- Users and organisations; sessions name owner, org and sharing; every sessions.* call checks access · [`b08a0819`](https://github.com/cluaiz/cluaiz/commit/b08a0819) · 2026-12-03
- Profile switch (users.switch) and per-organisation settings (delete_after_days, default_share) · [`a2f30fae`](https://github.com/cluaiz/cluaiz/commit/a2f30fae) · 2026-12-03
- Author on every message and agent step (user or agent + model) · [`b357fa94`](https://github.com/cluaiz/cluaiz/commit/b357fa94) · 2026-12-03
- Per-day action lines with month and overview totals; activity.* (day, month, overview, rebuild) · [`98187546`](https://github.com/cluaiz/cluaiz/commit/98187546) · 2026-12-03
- Remote_cache storage mode; org_id and owner columns with Postgres row level security · [`af812bc7`](https://github.com/cluaiz/cluaiz/commit/af812bc7) · 2026-12-03
- Users, organisations and activity copied to database stores as records · [`694a120e`](https://github.com/cluaiz/cluaiz/commit/694a120e) · 2026-12-03
- Remove a deleted organisation and its sessions once its own deleting_after has passed · [`468d505e`](https://github.com/cluaiz/cluaiz/commit/468d505e) · 2026-12-04
- The Engine makes session ids: memory::new_session_id, CEP sessions.create, CLI conversations use it · [`dfb3394b`](https://github.com/cluaiz/cluaiz/commit/dfb3394b) · 2026-12-04
- Connect_timeout_seconds (default 3) and down_for_seconds (default 15) per store; first write to a down database waits 3 s, not 10 s · [`960ddcfa`](https://github.com/cluaiz/cluaiz/commit/960ddcfa) · 2026-12-04
- Only Engine-made session ids open sessions; chat requests, sessions.*, agents.* and notes.* refuse a client-made id with session_not_found · [`adc33563`](https://github.com/cluaiz/cluaiz/commit/adc33563) · 2026-12-04
- Sessions.messages shows native Engine and CLI transcripts until the App writes its first edit; the first App write keeps the visible transcript · [`0181454b`](https://github.com/cluaiz/cluaiz/commit/0181454b) · 2026-12-04
- Embedding events in the session log with f16 vectors, live index, pending jobs and cosine search on every store · [`a72a94ce`](https://github.com/cluaiz/cluaiz/commit/a72a94ce) · 2026-12-05
- Vectors are embedding events in every session store, embedded by a background queue with limits and searched over CEP embeddings.* · [`f43d1cfc`](https://github.com/cluaiz/cluaiz/commit/f43d1cfc) · 2026-12-05
- Usage.get, system.backup with cluaiz restore, viewer role, OpenID Connect sign-in, and two Engines on one database keep every event once · [`8e1069a0`](https://github.com/cluaiz/cluaiz/commit/8e1069a0) · 2026-12-05
- Add backend record reads and deletes · [`6fe9771d`](https://github.com/cluaiz/cluaiz/commit/6fe9771d) · 2026-12-08
- Bridge record operations through the existing outbox · [`82fa7a18`](https://github.com/cluaiz/cluaiz/commit/82fa7a18) · 2026-12-08
- Route records through primary and replica stores · [`1ab7f6a5`](https://github.com/cluaiz/cluaiz/commit/1ab7f6a5) · 2026-12-08
- Read directory and activity from the primary store · [`2c5f349c`](https://github.com/cluaiz/cluaiz/commit/2c5f349c) · 2026-12-08
- Persist notes in the configured primary store · [`2ef00857`](https://github.com/cluaiz/cluaiz/commit/2ef00857) · 2026-12-08
- Persist agent definitions and avoid native record duplicates · [`f1eef5ed`](https://github.com/cluaiz/cluaiz/commit/f1eef5ed) · 2026-12-08
- Persist project metadata with operation locks · [`39f4c873`](https://github.com/cluaiz/cluaiz/commit/39f4c873) · 2026-12-09
- Persist project facts with operation locks · [`22e5f62f`](https://github.com/cluaiz/cluaiz/commit/22e5f62f) · 2026-12-09
- Bridge automation records to primary stores · [`b0506d36`](https://github.com/cluaiz/cluaiz/commit/b0506d36) · 2026-12-09
- Add primary prompt override read hook · [`d8459115`](https://github.com/cluaiz/cluaiz/commit/d8459115) · 2026-12-09
- Persist prompt override text and history through hook · [`a23aab91`](https://github.com/cluaiz/cluaiz/commit/a23aab91) · 2026-12-09
- Connect prompt overrides to record primary and replicas · [`0c66b47a`](https://github.com/cluaiz/cluaiz/commit/0c66b47a) · 2026-12-09
- Copy record envelopes between idle named backends · [`17fcebe5`](https://github.com/cluaiz/cluaiz/commit/17fcebe5) · 2026-12-09
- Snapshot and merge native notes for offline copy · [`e5fe85a2`](https://github.com/cluaiz/cluaiz/commit/e5fe85a2) · 2026-12-09
- Copy native user and organisation files explicitly · [`3e1db641`](https://github.com/cluaiz/cluaiz/commit/3e1db641) · 2026-12-09
- Merge native activity with validated chronological totals · [`177fdc53`](https://github.com/cluaiz/cluaiz/commit/177fdc53) · 2026-12-09
- Inventory and import native agent definitions · [`2c05c3af`](https://github.com/cluaiz/cluaiz/commit/2c05c3af) · 2026-12-09
- Copy native project metadata without moving folders · [`36fe552d`](https://github.com/cluaiz/cluaiz/commit/36fe552d) · 2026-12-10
- Storage.copy and switch_primary copy records, not only sessions · [`f0d09a69`](https://github.com/cluaiz/cluaiz/commit/f0d09a69) · 2026-12-10
- Storage.copy moves prompt overrides and their history · [`26a5c2f1`](https://github.com/cluaiz/cluaiz/commit/26a5c2f1) · 2026-12-10
- Export project facts and route native record snapshots · [`7ceb044a`](https://github.com/cluaiz/cluaiz/commit/7ceb044a) · 2026-12-13
- Restore facts to validated local project folders · [`2cf5462c`](https://github.com/cluaiz/cluaiz/commit/2cf5462c) · 2026-12-13

**Fixed**

- Agent chats named like App chats, no empty imported chats, no card written into a deleted chat; run 92 · [`48b0721a`](https://github.com/cluaiz/cluaiz/commit/48b0721a) · 2026-12-03
- A remote primary that is down no longer fails sessions.put_messages at the header read · [`6aee5cf2`](https://github.com/cluaiz/cluaiz/commit/6aee5cf2) · 2026-12-04
- While a remote store is down, sessions.put_messages queues only the changes against the last App message index · [`c2b052fa`](https://github.com/cluaiz/cluaiz/commit/c2b052fa) · 2026-12-04
- A remote store that is down when the Engine starts is connected lazily behind the outbox, with retries at most once per down_for_seconds · [`b360a890`](https://github.com/cluaiz/cluaiz/commit/b360a890) · 2026-12-04
- Two Engines starting at once on an empty Postgres database create the tables under an advisory lock instead of one failing on the type catalogue · [`885a9acc`](https://github.com/cluaiz/cluaiz/commit/885a9acc) · 2026-12-05
- Include queued files in session deletion reports · [`f6c4558e`](https://github.com/cluaiz/cluaiz/commit/f6c4558e) · 2026-12-09
- Persist organisation rules in the primary store · [`86998802`](https://github.com/cluaiz/cluaiz/commit/86998802) · 2026-12-09
- Lock SQL sequence allocation and event insertion · [`1c05721b`](https://github.com/cluaiz/cluaiz/commit/1c05721b) · 2026-12-10
- Agents.run, sessions.messages and the chat map read message texts kept as blobs · [`7e7b1fc6`](https://github.com/cluaiz/cluaiz/commit/7e7b1fc6) · 2026-12-10
- Keep private project facts in the private folder · [`b72cf27e`](https://github.com/cluaiz/cluaiz/commit/b72cf27e) · 2026-12-10
- Flush reopened outboxes before primary changes · [`ae7b9dd4`](https://github.com/cluaiz/cluaiz/commit/ae7b9dd4) · 2026-12-13
- Preserve issued note IDs on native copy · [`9c92bb86`](https://github.com/cluaiz/cluaiz/commit/9c92bb86) · 2026-12-13
- Preserve sessionless activity through database copies · [`9f3d82bc`](https://github.com/cluaiz/cluaiz/commit/9f3d82bc) · 2026-12-13
- Keep a queued outbox message once when its position file cannot be written · [`749d58b7`](https://github.com/cluaiz/cluaiz/commit/749d58b7) · 2026-12-15

**Updated**

- Remove legacy readers and moves (old sessions, kv_cache, shared blobs, registry.yaml, chat.import_app) · [`794c04c7`](https://github.com/cluaiz/cluaiz/commit/794c04c7) · 2026-12-03
- Chat -> session as the storage unit: memory/sessions, session.json, SessionHeader, sessions.* CEP methods, storage.session_config; no old names · [`e0930ffc`](https://github.com/cluaiz/cluaiz/commit/e0930ffc) · 2026-12-03
- Append-only ledger.jsonl with snapshots and shared turns; 8 ms per turn at 100,000 turns instead of 474 ms; one-off move script for ledger.json · [`bd750edd`](https://github.com/cluaiz/cluaiz/commit/bd750edd) · 2026-12-04
- Sessions.put_messages diffs against an App message index and reads only newer events; 222 ms instead of 2,433 ms after a restart at 9,000 messages · [`3bd025b6`](https://github.com/cluaiz/cluaiz/commit/3bd025b6) · 2026-12-04
- Name events by what happened (tool.uninstalled, security.alert_raised) · [`4acbeee5`](https://github.com/cluaiz/cluaiz/commit/4acbeee5) · 2026-12-08
- Prepare stable events for atomic append · [`7ef27892`](https://github.com/cluaiz/cluaiz/commit/7ef27892) · 2026-12-10
- Write the app index catch-up loop as an explicit loop · [`bf279b2d`](https://github.com/cluaiz/cluaiz/commit/bf279b2d) · 2026-12-11

### Serving and many users

**New**

- Chat turns queue per organisation for the loaded model and get HTTP 429 busy with Retry-After when the queue is full or the wait is too long · [`a44c35f4`](https://github.com/cluaiz/cluaiz/commit/a44c35f4) · 2026-12-05
- Slots and ctx_per_slot settings give the context one KV sequence per slot · [`20347741`](https://github.com/cluaiz/cluaiz/commit/20347741) · 2026-12-06
- Text turns share the model's steps, one per slot, through the host's job queue · [`19c3fd07`](https://github.com/cluaiz/cluaiz/commit/19c3fd07) · 2026-12-06
- MTP and media requests run alone between shared steps · [`b7321814`](https://github.com/cluaiz/cluaiz/commit/b7321814) · 2026-12-06

**Fixed**

- A shared-step request for a switched model gets the same error as one that runs alone · [`505aee76`](https://github.com/cluaiz/cluaiz/commit/505aee76) · 2026-12-06

**Updated**

- Name the saved KV feature session_kv everywhere (settings, module, records, kv.* fields) · [`2a9d8eff`](https://github.com/cluaiz/cluaiz/commit/2a9d8eff) · 2026-12-04

### OS sandbox and security

**New**

- Each API key is its own user u_token_<name>; keys have names, owner-only key methods; one-off move script for the old key format · [`896d5739`](https://github.com/cluaiz/cluaiz/commit/896d5739) · 2026-12-04
- Key storage setting, expiry, request windows, access log and alerts · [`5238ddfc`](https://github.com/cluaiz/cluaiz/commit/5238ddfc) · 2026-12-07

**Fixed**

- Count blocked wrong keys toward bad_key_burst; model set-chat refuses a model that is not installed (run 114) · [`541447cd`](https://github.com/cluaiz/cluaiz/commit/541447cd) · 2026-12-07
- Removing the last API key keeps authentication on · [`f8990ae8`](https://github.com/cluaiz/cluaiz/commit/f8990ae8) · 2026-12-10
- Refuse a wrong or revoked key while authentication is off · [`d087f7c0`](https://github.com/cluaiz/cluaiz/commit/d087f7c0) · 2026-12-10

**Updated**

- Remove the old unnamed-key format check and its script reference · [`77ea3493`](https://github.com/cluaiz/cluaiz/commit/77ea3493) · 2026-12-07
- Remove the six permission.json fields no Engine code reads · [`15886f48`](https://github.com/cluaiz/cluaiz/commit/15886f48) · 2026-12-07
- Fix three clippy warnings · [`2151a7c7`](https://github.com/cluaiz/cluaiz/commit/2151a7c7) · 2026-12-11
- Merge branch 'feat/key-security' · [`6fef5751`](https://github.com/cluaiz/cluaiz/commit/6fef5751) · 2026-12-12

### Model loading and planner

**Fixed**

- One load key per model file, so a chat after models.load does not load the model again · [`043bceb1`](https://github.com/cluaiz/cluaiz/commit/043bceb1) · 2026-12-03
- Size a gguf-split model by all its files, so a table kept in file 2 is counted · [`cff85662`](https://github.com/cluaiz/cluaiz/commit/cff85662) · 2026-12-05
- Registry writes use their own temporary file and one lock, so readers never see an empty registry · [`aefe79de`](https://github.com/cluaiz/cluaiz/commit/aefe79de) · 2026-12-07
- An MTP request runs alone only when no other request runs alone, so the next ones share steps · [`f4119b14`](https://github.com/cluaiz/cluaiz/commit/f4119b14) · 2026-12-07
- Request preflight reads load-time copies, so a request running alone no longer holds the next ones back · [`c9100363`](https://github.com/cluaiz/cluaiz/commit/c9100363) · 2026-12-07
- Keep generation context reports with their requests · [`6c638150`](https://github.com/cluaiz/cluaiz/commit/6c638150) · 2026-12-14
- Say gated only for gated repos and refuse graphs of unsupported packages · [`b8d9c2fa`](https://github.com/cluaiz/cluaiz/commit/b8d9c2fa) · 2026-12-15

**Updated**

- Move EngineHost load and dispatch into host_load.rs and host_dispatch.rs · [`7e429255`](https://github.com/cluaiz/cluaiz/commit/7e429255) · 2026-12-10
- Apply clippy fixes · [`618f2f50`](https://github.com/cluaiz/cluaiz/commit/618f2f50) · 2026-12-11

### Hardware detection

**Fixed**

- Keep one NVML session per process so live VRAM readings stop leaking eventfds · [`f5ab699d`](https://github.com/cluaiz/cluaiz/commit/f5ab699d) · 2026-12-07

### Chat, tool calls and structured output

**Fixed**

- A turn for another model waits for the running turns, so a switch never unloads a model in use · [`a6ed1378`](https://github.com/cluaiz/cluaiz/commit/a6ed1378) · 2026-12-08
- Admission hand-off without expect · [`7d9381f1`](https://github.com/cluaiz/cluaiz/commit/7d9381f1) · 2026-12-08
- Engine-mode history keeps user messages over 8 KB · [`419c4cf1`](https://github.com/cluaiz/cluaiz/commit/419c4cf1) · 2026-12-10

**Updated**

- Move the after-turn helpers from preflight.rs into turn_parts.rs · [`50248c92`](https://github.com/cluaiz/cluaiz/commit/50248c92) · 2026-12-10
- Split PreparedChatContext::prepare into model, history and tools steps in preflight/ · [`6853c78b`](https://github.com/cluaiz/cluaiz/commit/6853c78b) · 2026-12-10
- Reuse the installed model registry within one request · [`e5f2ee9d`](https://github.com/cluaiz/cluaiz/commit/e5f2ee9d) · 2026-12-14

### Agents and automation

**New**

- Agents inside sessions: AGENT.md, own conversation per agent, nesting, agents.* (list, get, set, delete, run); path ids for nested sessions · [`a03ec0bc`](https://github.com/cluaiz/cluaiz/commit/a03ec0bc) · 2026-12-03
- Terminal agent steps in its session and activity; git commit/push in any command; last flow names; outbox delete race · [`5d447e5d`](https://github.com/cluaiz/cluaiz/commit/5d447e5d) · 2026-12-04
- Agent_run tool, the chat model gives a task to a session's agent · [`3e62d16a`](https://github.com/cluaiz/cluaiz/commit/3e62d16a) · 2026-12-04
- Read definitions and settings from primary storage · [`7d60f58e`](https://github.com/cluaiz/cluaiz/commit/7d60f58e) · 2026-12-09
- Export definitions and run state to record stores · [`58ff8572`](https://github.com/cluaiz/cluaiz/commit/58ff8572) · 2026-12-13
- Restore project definitions and session state · [`cf189e38`](https://github.com/cluaiz/cluaiz/commit/cf189e38) · 2026-12-13

**Fixed**

- An agent with no model of its own runs on the asking model, so agent_run no longer unloads the main model mid-turn · [`3c02f9dd`](https://github.com/cluaiz/cluaiz/commit/3c02f9dd) · 2026-12-04
- Lock complete definition and settings operations · [`759f0da9`](https://github.com/cluaiz/cluaiz/commit/759f0da9) · 2026-12-09
- Persist previous and idempotency state · [`1d32fbf6`](https://github.com/cluaiz/cluaiz/commit/1d32fbf6) · 2026-12-09
- Persist trigger state and recover storage failures · [`e2f70f40`](https://github.com/cluaiz/cluaiz/commit/e2f70f40) · 2026-12-09
- Propagate run journal storage errors · [`b9a1ecbb`](https://github.com/cluaiz/cluaiz/commit/b9a1ecbb) · 2026-12-09
- Discover runs from configured primary stores · [`4893e1c4`](https://github.com/cluaiz/cluaiz/commit/4893e1c4) · 2026-12-09
- Bind definitions to stable project scopes · [`af99cb1b`](https://github.com/cluaiz/cluaiz/commit/af99cb1b) · 2026-12-09
- Preserve active runs across project renames · [`1a980ac2`](https://github.com/cluaiz/cluaiz/commit/1a980ac2) · 2026-12-09
- Resolve missing home paths through existing ancestors · [`e961c5d7`](https://github.com/cluaiz/cluaiz/commit/e961c5d7) · 2026-12-10
- Delimit Linux process group IDs on cancellation and timeout · [`80bbc114`](https://github.com/cluaiz/cluaiz/commit/80bbc114) · 2026-12-14
- Preserve step IDs and kinds during session replay · [`fa222678`](https://github.com/cluaiz/cluaiz/commit/fa222678) · 2026-12-14
- Check owners across each restore batch before writing files · [`c54f6205`](https://github.com/cluaiz/cluaiz/commit/c54f6205) · 2026-12-14

**Updated**

- Automations live in projects, runs are sessions; flows.* -> automations.* · [`63896253`](https://github.com/cluaiz/cluaiz/commit/63896253) · 2026-12-03
- No flow names left in code; triggers listen for every project · [`db59647a`](https://github.com/cluaiz/cluaiz/commit/db59647a) · 2026-12-03
- Share validated saved state storage · [`2324b577`](https://github.com/cluaiz/cluaiz/commit/2324b577) · 2026-12-09
- Expose guarded project folder operations · [`0b620bde`](https://github.com/cluaiz/cluaiz/commit/0b620bde) · 2026-12-09
- Split tools.rs and mod.rs below 1,000 lines · [`255571fc`](https://github.com/cluaiz/cluaiz/commit/255571fc) · 2026-12-10
- Apply clippy machine fixes · [`32c711e5`](https://github.com/cluaiz/cluaiz/commit/32c711e5) · 2026-12-11
- Apply clippy fixes · [`9d06da3f`](https://github.com/cluaiz/cluaiz/commit/9d06da3f) · 2026-12-11

### API and CEP

**New**

- Projects.*, storage rules and sync, chat headers, pages and App message view, fs.choose_folder, project_id on chat requests, full App chat import; run 90 · [`9f5b2de0`](https://github.com/cluaiz/cluaiz/commit/9f5b2de0) · 2026-12-03
- Config.get reports engine.max_attachment_bytes · [`ec431bdf`](https://github.com/cluaiz/cluaiz/commit/ec431bdf) · 2026-12-06
- Limit a principal to CEP method groups · [`b048859f`](https://github.com/cluaiz/cluaiz/commit/b048859f) · 2026-12-07
- API key checks, tokens.show and tokens.rotate, security access log and alerts · [`16b29e14`](https://github.com/cluaiz/cluaiz/commit/16b29e14) · 2026-12-07
- Verify full session histories and route native storage copies · [`3b889442`](https://github.com/cluaiz/cluaiz/commit/3b889442) · 2026-12-13

**Fixed**

- The wrong-key block never refuses the owner's session token; run 113 live test · [`30fc70f4`](https://github.com/cluaiz/cluaiz/commit/30fc70f4) · 2026-12-07
- README method names match the registry; refuse remove_* verbs; registry load reads without the write lock · [`7544fa4b`](https://github.com/cluaiz/cluaiz/commit/7544fa4b) · 2026-12-08
- Return prompt primary read errors to callers · [`344b7695`](https://github.com/cluaiz/cluaiz/commit/344b7695) · 2026-12-09
- /api/chat errors keep the Engine's code next to Ollama's error text · [`63fdead6`](https://github.com/cluaiz/cluaiz/commit/63fdead6) · 2026-12-10

**Updated**

- One verb per meaning (delete, uninstall, unlink, retract, unset, update) and refuse 'remove' at registration · [`ea7f920f`](https://github.com/cluaiz/cluaiz/commit/ea7f920f) · 2026-12-07

### Speech, vision, documents and cloud providers

**New**

- Prompt caching marks for Claude and cached prompt tokens in usage · [`25ee78c6`](https://github.com/cluaiz/cluaiz/commit/25ee78c6) · 2026-12-10

**Fixed**

- Forward chat request fields · [`73a358b4`](https://github.com/cluaiz/cluaiz/commit/73a358b4) · 2026-12-07
- Carry remaining answer limits across tool steps and retries · [`c9b81e1e`](https://github.com/cluaiz/cluaiz/commit/c9b81e1e) · 2026-12-14

**Updated**

- Separate cuDNN manifest detection and loading · [`c1afc8b2`](https://github.com/cluaiz/cluaiz/commit/c1afc8b2) · 2026-12-13
- Move unchanged runtime downloads into their own module · [`8ebe2623`](https://github.com/cluaiz/cluaiz/commit/8ebe2623) · 2026-12-13

### CLI, logs and installer

**New**

- Each request generates in its slot's KV sequence instead of sequence 0 · [`6a261d93`](https://github.com/cluaiz/cluaiz/commit/6a261d93) · 2026-12-06
- Step scheduler runs one llama_decode per step over every slot's request · [`e4afecba`](https://github.com/cluaiz/cluaiz/commit/e4afecba) · 2026-12-06
- Cluaiz token session prints the owner session token · [`808d4361`](https://github.com/cluaiz/cluaiz/commit/808d4361) · 2026-12-07
- Cep_version() in the C ABI; CEP README states the version rule · [`ad52d878`](https://github.com/cluaiz/cluaiz/commit/ad52d878) · 2026-12-08

**Fixed**

- Accept a piped yes with a byte order mark in flow save and enable; name both causes of ONNX CPU placement in the log · [`dfb8b469`](https://github.com/cluaiz/cluaiz/commit/dfb8b469) · 2026-12-01
- Pull picker names each bundle by quantization, size, parts and extras, smallest first · [`2643fa80`](https://github.com/cluaiz/cluaiz/commit/2643fa80) · 2026-12-04
- The embeddings arm of config.set sits before the engine arm (a misplaced hunk in the embeddings commit did not compile) · [`4f6f6b3f`](https://github.com/cluaiz/cluaiz/commit/4f6f6b3f) · 2026-12-05
- Chat bridge passes the raw tool_choice and the parsed tools, as llama.cpp b13004 parses them · [`d4d6542a`](https://github.com/cluaiz/cluaiz/commit/d4d6542a) · 2026-12-05
- Pass generated token ids to llama.cpp's chat parser so Qwen3.5 tool calls parse · [`03e961d3`](https://github.com/cluaiz/cluaiz/commit/03e961d3) · 2026-12-06
- Take the request's parallel_tool_calls and return every call of the answer · [`cdee9e8b`](https://github.com/cluaiz/cluaiz/commit/cdee9e8b) · 2026-12-07
- Align fallback revision with the submodule and check it in CI · [`919e4502`](https://github.com/cluaiz/cluaiz/commit/919e4502) · 2026-12-14

**Updated**

- Sync the fork with upstream llama.cpp b13004 (Qwen4 support); mtmd audio struct mirrors follow upstream's new fields · [`a1041d66`](https://github.com/cluaiz/cluaiz/commit/a1041d66) · 2026-12-05
- Native/stream.rs moves to native/stream/mod.rs, unchanged · [`d1d23036`](https://github.com/cluaiz/cluaiz/commit/d1d23036) · 2026-12-05
- Native/stream is split into one file per part (request, thinking, template, fit, prefill, constraints, decode, context shift, MTP guard, output, sequence, run); outputs unchanged · [`3be25bf5`](https://github.com/cluaiz/cluaiz/commit/3be25bf5) · 2026-12-05
- Checkpoints and last-answer reports move from NativeLlama into one Slot per KV sequence · [`344d3078`](https://github.com/cluaiz/cluaiz/commit/344d3078) · 2026-12-06
- Settings values are lowercase only, one name per setting (no aliases) · [`b08ef2e6`](https://github.com/cluaiz/cluaiz/commit/b08ef2e6) · 2026-12-07
- Settings.json keys kv and context match their config sections · [`9fb1d0f2`](https://github.com/cluaiz/cluaiz/commit/9fb1d0f2) · 2026-12-07
- Remove the old engine/ folder move at start (no migration code in the beta) · [`c7fd35ee`](https://github.com/cluaiz/cluaiz/commit/c7fd35ee) · 2026-12-08
- Gguf section is flat (n_gpu_layers, n_ctx, think_mode... at the top), no nested groups · [`1cf06d0f`](https://github.com/cluaiz/cluaiz/commit/1cf06d0f) · 2026-12-08
- Move session.rs tests into session_tests.rs unchanged · [`f30302c7`](https://github.com/cluaiz/cluaiz/commit/f30302c7) · 2026-12-10
- Move NativeLlama load and context calls into core_load.rs · [`b3cc9f82`](https://github.com/cluaiz/cluaiz/commit/b3cc9f82) · 2026-12-10

### Build, CI and cleanup

**Fixed**

- Keep link checks inside the current checkout · [`5a915a8e`](https://github.com/cluaiz/cluaiz/commit/5a915a8e) · 2026-12-12

**Updated**

- Cargo update and sqlx 0.9 without rsa (GHSA-c38w-74pg-36hr) · [`68a7ba88`](https://github.com/cluaiz/cluaiz/commit/68a7ba88) · 2026-12-07
- Run the builder tests with the crates that build without llama.cpp · [`04c41fdf`](https://github.com/cluaiz/cluaiz/commit/04c41fdf) · 2026-12-15
- 0.3.0 · [`25084b9a`](https://github.com/cluaiz/cluaiz/commit/25084b9a) · 2026-12-15

### Docs

**cep** (8)

- Pages for projects.*, chat stores, chat headers and messages, fs.choose_folder; registry entries · [`0ba932cf`](https://github.com/cluaiz/cluaiz/commit/0ba932cf) · 2026-12-03
- Describe API key method groups in the protocol README · [`3de101de`](https://github.com/cluaiz/cluaiz/commit/3de101de) · 2026-12-07
- Generate OpenRPC from live registry · [`47d41dc9`](https://github.com/cluaiz/cluaiz/commit/47d41dc9) · 2026-12-07
- Refresh live registry and storage sync index · [`13d5855d`](https://github.com/cluaiz/cluaiz/commit/13d5855d) · 2026-12-09
- Describe the six params that had empty descriptions · [`f334cec7`](https://github.com/cluaiz/cluaiz/commit/f334cec7) · 2026-12-10
- Full references for the 59 short CEP method pages · [`88e8cad0`](https://github.com/cluaiz/cluaiz/commit/88e8cad0) · 2026-12-10
- Full references for the five tokens.* pages · [`bb71602b`](https://github.com/cluaiz/cluaiz/commit/bb71602b) · 2026-12-10
- List every method change from 0.2.0 to the beta freeze · [`16e7508d`](https://github.com/cluaiz/cluaiz/commit/16e7508d) · 2026-12-12

**benchmarks** (5)

- Pin the archived MTP evidence to its revision · [`5b16401b`](https://github.com/cluaiz/cluaiz/commit/5b16401b) · 2026-12-14
- Map ignored checks and the organisation copy boundary · [`df1234e9`](https://github.com/cluaiz/cluaiz/commit/df1234e9) · 2026-12-14
- Record run 137 transfers, GPU checks and failed retries · [`955a155d`](https://github.com/cluaiz/cluaiz/commit/955a155d) · 2026-12-14
- Record run 139 recovery, replay and CUDA results · [`b2721303`](https://github.com/cluaiz/cluaiz/commit/b2721303) · 2026-12-14
- Note the later fix of the run 73 load_tool media step gap · [`98b0716f`](https://github.com/cluaiz/cluaiz/commit/98b0716f) · 2026-12-15

**general** (2)

- Drop outdated draft, pre-release and experimental labels; automation, MTP and the model tables describe what the Engine does · [`8d9fc6bf`](https://github.com/cluaiz/cluaiz/commit/8d9fc6bf) · 2026-12-01
- Features page lists the 0.3.0 features; last key, sessions names and registry notes match the code · [`f31a74c9`](https://github.com/cluaiz/cluaiz/commit/f31a74c9) · 2026-12-16

**speech** (2)

- GGUF speech and Audio8 headings without the experimental label · [`ec6f4708`](https://github.com/cluaiz/cluaiz/commit/ec6f4708) · 2026-12-01
- The Audio8 pull id and what a pull refuses · [`c4f8931e`](https://github.com/cluaiz/cluaiz/commit/c4f8931e) · 2026-12-15

**test** (2)

- Run 89 side-by-side recording of the four-prompt serve test in the SSD streaming page · [`aee8cac4`](https://github.com/cluaiz/cluaiz/commit/aee8cac4) · 2026-12-04
- Runs 106 and 108, the Linux link failure was a stale build folder · [`e3210e01`](https://github.com/cluaiz/cluaiz/commit/e3210e01) · 2026-12-06

**storage** (2)

- Record prompt parity checks and refresh index · [`a80dc393`](https://github.com/cluaiz/cluaiz/commit/a80dc393) · 2026-12-09
- Add the storage guide: stores, rules, replicas and whole-store copy · [`07ff7002`](https://github.com/cluaiz/cluaiz/commit/07ff7002) · 2026-12-10

**chat** (2)

- Record the Granite tool-step check of 2026-12-11 · [`2d420d72`](https://github.com/cluaiz/cluaiz/commit/2d420d72) · 2026-12-11
- Update links after the preflight split · [`965b3e9d`](https://github.com/cluaiz/cluaiz/commit/965b3e9d) · 2026-12-12

**readme** (2)

- Correct workflow triggers and session token command · [`c66a76c9`](https://github.com/cluaiz/cluaiz/commit/c66a76c9) · 2026-12-14
- Storage, teams and Audio8 in the feature table · [`42e8a4de`](https://github.com/cluaiz/cluaiz/commit/42e8a4de) · 2026-12-16

**contributing** (1)

- Pull request template, PR check (template, issue, 800-line limit, one open PR for new contributors) and AGENTS.md for coding agents · [`a0544680`](https://github.com/cluaiz/cluaiz/commit/a0544680) · 2026-12-01

**memory** (1)

- README as the Engine's storage layer: folder tree, agents, long chats, three new figures · [`799ce4d1`](https://github.com/cluaiz/cluaiz/commit/799ce4d1) · 2026-12-04

**community** (1)

- New Discord invite that does not expire (the old one had expired) · [`e6c06f33`](https://github.com/cluaiz/cluaiz/commit/e6c06f33) · 2026-12-04

**engine** (1)

- Which memory API to use (sessions, notes, workspace memory) · [`d21e5e96`](https://github.com/cluaiz/cluaiz/commit/d21e5e96) · 2026-12-08

**runtime** (1)

- Vram_margins and load_history live in config/; settings key is kv · [`20cd40ff`](https://github.com/cluaiz/cluaiz/commit/20cd40ff) · 2026-12-08

**prompts** (1)

- Describe primary storage and outage errors · [`b373962d`](https://github.com/cluaiz/cluaiz/commit/b373962d) · 2026-12-09

**providers** (1)

- Record the first live prompt-cache hit (Gemini 2.5 Flash, 2,032 cached tokens) · [`b2208f7f`](https://github.com/cluaiz/cluaiz/commit/b2208f7f) · 2026-12-10

**runs** (1)

- Point commit references at the cleaned-up commit ids · [`61929a2b`](https://github.com/cluaiz/cluaiz/commit/61929a2b) · 2026-12-15

**release** (1)

- Release notes and CHANGELOG for 0.3.0 cover every commit up to the version change · [`a274c03d`](https://github.com/cluaiz/cluaiz/commit/a274c03d) · 2026-12-15

### Tests

**cloud** (10)

- Run 116, the four run 115 fixes checked on the CPU VM · [`a505349a`](https://github.com/cluaiz/cluaiz/commit/a505349a) · 2026-12-07
- Run 118, L4 recheck of run 115 fixes · [`6072bd21`](https://github.com/cluaiz/cluaiz/commit/6072bd21) · 2026-12-08
- Run 119, L4 recheck of model-switch fix · [`2da922bb`](https://github.com/cluaiz/cluaiz/commit/2da922bb) · 2026-12-08
- Record run 134 and run 135 results and scripts · [`4bee7a10`](https://github.com/cluaiz/cluaiz/commit/4bee7a10) · 2026-12-13
- Record run 136 MongoDB live, 4B tools, and L4 CUDA build · [`d74c555e`](https://github.com/cluaiz/cluaiz/commit/d74c555e) · 2026-12-13
- Record run 137 raw results and sanitized scripts · [`1e953600`](https://github.com/cluaiz/cluaiz/commit/1e953600) · 2026-12-14
- Record run 139 recheck raw results and scripts · [`d5e789a8`](https://github.com/cluaiz/cluaiz/commit/d5e789a8) · 2026-12-14
- Record run 140 ownership, CPU context and sandbox checks · [`ded35623`](https://github.com/cluaiz/cluaiz/commit/ded35623) · 2026-12-14
- Record run 141 beta verification at ded35623 · [`81e7b904`](https://github.com/cluaiz/cluaiz/commit/81e7b904) · 2026-12-15
- Record runs 142 and 142b, answer speed and speech · [`26ad9233`](https://github.com/cluaiz/cluaiz/commit/26ad9233) · 2026-12-15

**serving** (6)

- Run 105, chat load baseline on L4 and CPU, admission queue end to end · [`3fe21415`](https://github.com/cluaiz/cluaiz/commit/3fe21415) · 2026-12-05
- Run 112 scripts for the multi-user load ladder, edge cases, soak, speed and golden · [`f3067911`](https://github.com/cluaiz/cluaiz/commit/f3067911) · 2026-12-06
- Run 112 driver detaches HEAD before it fetches the branch bundle · [`6d6f2e63`](https://github.com/cluaiz/cluaiz/commit/6d6f2e63) · 2026-12-06
- Run 112, slots on a 4-vCPU CPU VM: ladder 1-100 users, speed, golden, edge cases, soak · [`57f2f01d`](https://github.com/cluaiz/cluaiz/commit/57f2f01d) · 2026-12-06
- Run 112 follow-up soak with 2,048-token slots, 70 requests and 0 errors · [`18841d16`](https://github.com/cluaiz/cluaiz/commit/18841d16) · 2026-12-06
- Run 115, slots on the L4 GPU: ladder, tool calls, edge cases, golden, soaks; 4 bugs found · [`e0811c0b`](https://github.com/cluaiz/cluaiz/commit/e0811c0b) · 2026-12-07

**ssd** (4)

- Run 89, released 0.2.0 vs llama.cpp b12925 on Qwen3-30B-A3B larger than VRAM + RAM, with recordings · [`a8cef1fb`](https://github.com/cluaiz/cluaiz/commit/a8cef1fb) · 2026-12-02
- Run 89 recordings of the four-prompt serve test · [`6b180035`](https://github.com/cluaiz/cluaiz/commit/6b180035) · 2026-12-03
- Run 89 laptop recording, MiniCPM-V 35B-A3B, and the models.load reload bug · [`f0c6f4ef`](https://github.com/cluaiz/cluaiz/commit/f0c6f4ef) · 2026-12-03
- Measure serving with cache and expert prefetch disabled · [`7f4f4833`](https://github.com/cluaiz/cluaiz/commit/7f4f4833) · 2026-12-14

**memory** (4)

- Run 93, session rename on the owner's home · [`619f0f49`](https://github.com/cluaiz/cluaiz/commit/619f0f49) · 2026-12-03
- MariaDB conformance passes; WSL idle stop was the connect failure · [`697f57f6`](https://github.com/cluaiz/cluaiz/commit/697f57f6) · 2026-12-03
- Run 100, owner's home checked for old formats; one-off move script with dry run · [`652c15bd`](https://github.com/cluaiz/cluaiz/commit/652c15bd) · 2026-12-04
- Run 101, memory and storage end to end on a CPU VM; ledger turn cost measured · [`70068587`](https://github.com/cluaiz/cluaiz/commit/70068587) · 2026-12-04

**bench** (4)

- Run 104, Qwen4-35B-A3B does not load on Engine 0.2.0 (tokenizer qwen4 missing) · [`6fb98b5a`](https://github.com/cluaiz/cluaiz/commit/6fb98b5a) · 2026-12-05
- Run 107, Qwen4-35B-A3B on the L4 full GPU and with SSD streaming, fork sync checks · [`bb86a673`](https://github.com/cluaiz/cluaiz/commit/bb86a673) · 2026-12-05
- Run 107 raw results and scripts · [`b0b4eb9b`](https://github.com/cluaiz/cluaiz/commit/b0b4eb9b) · 2026-12-05
- Run 110, stream split speed on the L4 and the run 107 gaps to the 0.2.0 release · [`94b70f17`](https://github.com/cluaiz/cluaiz/commit/94b70f17) · 2026-12-06

**chat** (4)

- Record single-session model switching run 117 · [`66bb4f42`](https://github.com/cluaiz/cluaiz/commit/66bb4f42) · 2026-12-07
- Run 129, model switch in the middle of a chat (freeze item 11) · [`08709e79`](https://github.com/cluaiz/cluaiz/commit/08709e79) · 2026-12-10
- Compare Granite recall after ledger and client tool history · [`072708ab`](https://github.com/cluaiz/cluaiz/commit/072708ab) · 2026-12-14
- Compare overlapping context reports with isolated prompt baselines · [`3c328840`](https://github.com/cluaiz/cluaiz/commit/3c328840) · 2026-12-14

**release** (3)

- Run 87, 0.2.0 end to end on a fresh 16 GB L4 VM: install, 35/35 checks, ONNX on CUDA, a flow · [`77b750cd`](https://github.com/cluaiz/cluaiz/commit/77b750cd) · 2026-12-01
- Run 88, 0.2.0 end to end on the Windows laptop: install, 17/17 checks twice, ONNX on CUDA, a flow · [`57fc2dc7`](https://github.com/cluaiz/cluaiz/commit/57fc2dc7) · 2026-12-01
- Run 114, non-GPU release checks on a CPU VM: CEP contract, every tool and CLI command, slots, soak, orgs, backup, key security branch · [`5a527a24`](https://github.com/cluaiz/cluaiz/commit/5a527a24) · 2026-12-07

**cep** (3)

- Docs generator output no longer depends on serde_json preserve_order; sessions.create page body; fs contract lists the nine fs methods · [`6ab01de7`](https://github.com/cluaiz/cluaiz/commit/6ab01de7) · 2026-12-04
- Update journeys for current tasks and home layout · [`885aef60`](https://github.com/cluaiz/cluaiz/commit/885aef60) · 2026-12-07
- Check nine filesystem methods in journey · [`20c553ad`](https://github.com/cluaiz/cluaiz/commit/20c553ad) · 2026-12-07

**embeddings** (2)

- Run 103, embeddings on Postgres, MariaDB, MongoDB and through the Engine; move script for memory/vectors · [`f0da1d59`](https://github.com/cluaiz/cluaiz/commit/f0da1d59) · 2026-12-05
- Run 104, embeddings on cloud VMs (S3, Postgres and MongoDB primaries, small machine, L4 GPU, kill -9) · [`2e3b9845`](https://github.com/cluaiz/cluaiz/commit/2e3b9845) · 2026-12-05

**llama** (1)

- Run 106, 14 fixed cases give the same outputs before and after the native/stream split · [`8fc9d35c`](https://github.com/cluaiz/cluaiz/commit/8fc9d35c) · 2026-12-05

**teams** (1)

- Run 108, backup and restore, usage, viewer, OpenID Connect and two Engines on Postgres through running Engines · [`e063491b`](https://github.com/cluaiz/cluaiz/commit/e063491b) · 2026-12-05

**cli** (1)

- Config set test uses custom_context_window and refuses the removed n_ctx name · [`985b7346`](https://github.com/cluaiz/cluaiz/commit/985b7346) · 2026-12-10

**execution** (1)

- Check timeout child exit without cmdlet startup · [`9909b3d4`](https://github.com/cluaiz/cluaiz/commit/9909b3d4) · 2026-12-10

**media** (1)

- Artifact acceptance calls pdf_render::with_document with two arguments · [`3904403e`](https://github.com/cluaiz/cluaiz/commit/3904403e) · 2026-12-10

**core** (1)

- Enforce beta settings names and lowercase values · [`752c350e`](https://github.com/cluaiz/cluaiz/commit/752c350e) · 2026-12-13

**benchmarks** (1)

- Archive Windows checks and trace storage and cloud coverage · [`0fc87d13`](https://github.com/cluaiz/cluaiz/commit/0fc87d13) · 2026-12-14

**onnx** (1)

- Locate the CUDA provider pair for nested Linux test binaries · [`e5c019fa`](https://github.com/cluaiz/cluaiz/commit/e5c019fa) · 2026-12-14

**builder** (1)

- Media package fixture uses the current manifest fields · [`692f3625`](https://github.com/cluaiz/cluaiz/commit/692f3625) · 2026-12-15

Found a bug? Open an issue with the output of `cluaiz --version` and `cluaiz status`.
