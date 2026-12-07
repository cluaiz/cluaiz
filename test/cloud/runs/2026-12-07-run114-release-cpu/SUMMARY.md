<!-- name: Run 114: release checks on a CPU VM
description: The non-GPU release checks for 0.3.0 beta on a 4-vCPU CPU VM: CEP contract, every registry tool, every CLI command, queue and slots, soak, embeddings, sessions, orgs and roles, usage, backup and restore, health and metrics, and the feat/key-security branch. -->

# Run 114: release checks on a CPU VM (2026-12-07)

Machine: Google Cloud `e2-standard-4` (4 vCPU, 16 GB), Ubuntu 24.04, VM `cluaiz-mu-cpu`, stopped after the run.
Builds: `main` at 18841d16 and branch `feat/key-security` at 3de101de (not merged; built in a separate worktree),
both `cargo build -p cmd --release --no-default-features` (the CPU build). main: 6 min 33 s, peak 2.6 GB;
the branch: 27 min 06 s (it ran next to the tests).
Homes: fresh `CLUAIZ_HOME` folders under `~/r114/homes`, port 8011 (the wave_b journeys use 8012 because they refuse
8011). Chat model Qwen3-0.6B Q4_K_M (Qwen3-1.7B for the model-switch case); embeddings bge-small-en-v1.5 and
all-MiniLM-L6-v2 Q4_K_M. Driver: `scripts/run114.sh <step>`. Every raw output is in `results/`; usernames replaced
with `<user>`, no key text in any file.

## Results

| Item | Result | Numbers | Raw |
|---|---|---|---|
| Health and metrics | PASS | `/health` 200; `/metrics` 404 by default (`ops.metrics_enabled` off), 200 with 6 `# TYPE` lines when on | `cep_contract.out` |
| CEP contract | PASS | `rpc.discover` 171 methods = 155 in `openrpc.json` + 16 `automations.*` pages; unknown parameter refused with -32602 by all 171; 70 read methods called with their documented example: 40 results, 30 typed errors, 0 internal errors; parse error -32700, unknown method -32601, batch | `cep_contract.out` |
| MCP over HTTP and stdio (`test/cep/mcp_journey.py`) | PASS | 14 / 14 | `mcp_journey.out` |
| `test/cep/journeys.py` | not run to the end (stale script) | 5 checks passed, then it calls `chat.import_app`, a method that no longer exists | `cep_journeys.out` |
| wave_b journeys (fs, system, models, tools) | not run (stale script) | `journey_home.py` wants a seed home with `engine/config`, the layout before `config/` | `wave_b_*.out` |
| Every registry tool (6 plugins, 7 MCP servers, 11 skills) | PASS except `browser` | 67 / 70: install, every plugin function, every exposed MCP function tried, `SKILL.md` of every skill, remove. `browser` (3 calls) fails: Chrome does not start on this VM, also outside the Engine | `tools_all.out`, `tools_all.json` |
| Every CLI command | PASS, 1 bug | 146 / 147: `-h` of every command and subcommand, then list, show, rm, status, calibrate, config, permission, model, provider, token, skill / plugin / mcp, run, bench, ps, storage, ingest, automation (validate, save, run, logs, enable, disable, remove), agent, `mcp-server` stdio, restore | `cli_all.out` |
| Queue full, HTTP 429 | PASS | slots 1, `max_queued` 4: 9 sent, 4 got 429 `busy` at once, 5 answered; slots 4: 12 sent, 4 got 429, 8 answered | `edge_slots1.out`, `edge_slots4.out` |
| Several users, slots 1 against 4 | PASS, 0 errors | table below | `ladder_slots*.out` |
| Edge cases (cancel, too long, same prompt x8, model switch) | slots 4: 5 / 5; slots 1: 3 / 5 | the 2 at slots 1 are 429 `busy` answers from the queue limit of 4 the script sets, which `edge.py` (written for many slots) counts as missing answers; not a bug | `edge_slots*.out` |
| Soak, 4 users, slots 4, 30 minutes | PASS | 207 requests, 0 errors, 26,833 tokens; RSS 1,618-1,622 MB the whole time; 0 `panic` lines in the server log | `soak.out` |
| Embeddings (run 104's `e2e_embeddings.py`) | PASS | 20 / 20 (queue, search by meaning, edits, documents, other users kept out, model change, restart, big session, per-minute limit) | `embeddings.out` |
| Sessions | PASS | create, put (same ids twice: still 10), messages, page, header, list, export, import into a new session (10 messages), delete; `sessions.search` over plain messages without cards gave no results (it searches cards, as its page says) | `cep_contract.out` |
| Orgs and roles | PASS | 29 / 29: owner, admin, member, viewer, outsider; viewer write -32002 and chat 403 `read_only`; outsider cannot read; member cannot add members; removed member loses access; working org, default share, 7-day delete date, personal org kept | `orgs.out` |
| `usage.get`, `system.backup` + `cluaiz restore`, OIDC, viewer (run 108's script, without its Postgres part) | PASS | 13 / 13: backup 8 files, 4,067 bytes; restore put back 8 files and kept the old copy; same messages after; refused while serving; usage 2 requests, 31 in / 12 out tokens, CSV | `ops_auth.out` |
| `cep_docs` and unit tests of security, cep, core | PASS | `cep_docs` 1 passed; 112 passed, 0 failed | `cep_docs.out`, `unit_small.out` |
| Key security branch, auth off | PASS | 32 / 32 (below) | `keys_phase1.out` |
| Key security branch, auth on | 8 / 9, 1 bug | below | `keys_phase2.out`, `keys_cli.out` |

Several users at once, Qwen3-0.6B, `ctx_per_slot` 1024, 64 tokens, 2 rounds, after every build had finished
(`ladder_slots*.out`; the `*_during_build.out` copies ran next to the branch build and are not used):

| Users | slots 1: total t/s | per user t/s | first token p50 | slots 4: total t/s | per user t/s | first token p50 |
|---|---|---|---|---|---|---|
| 1 | 40.1 | 41.6 | 0.08 s | 39.8 | 41.4 | 0.09 s |
| 4 | 38.5 | 41.6 | 3.1 s | 51.7 | 15.1 | 0.58 s |
| 8 | 38.2 | 41.8 | 6.3 s | 49.8 | 13.6 | 4.4 s |
| 16 | 38.6 | 41.5 | 12.9 s | 46.5 | 13.0 | 10.3 s |

0 errors at every level.

### Key security branch (`feat/key-security`)

Server bound to 0.0.0.0 for this run only, so a request to the VM's own address 10.128.0.28 is not loopback.

| Check | Result |
|---|---|
| Plain storage: `tokens.show` gives the same key; `tokens.list` never holds it | PASS |
| `config.set auth key_storage hash`: plain key leaves `permission.json`, `tokens.show` -> `key_hashed`, the converted key still works, new keys stored as hash | PASS |
| `tokens.rotate`: new key works and differs; with auth on the old key gets 401 | PASS |
| Key limit 3 / 60 s: 200 with `X-RateLimit-Remaining` 2, 1, 0, then 429 `rate_limited` with `Retry-After`, `X-RateLimit-Limit` 3 and `X-RateLimit-Reset`; also on `/v1/cep` | PASS |
| Two windows (100 / 60 s and 2 / day): the tighter wins (200, 200, 429) | PASS |
| `auth.rate_limit.enabled` with 2 / 60 s: applies to a key without its own; the owner's session token is never limited | PASS |
| `sources: loopback` key: 200 from 127.0.0.1, refused from 10.128.0.28; a normal key 200 from 10.128.0.28 | PASS |
| Scopes and groups: reader key may call `models.list`; `config.get` -> `forbidden`; `tokens.create` refused | PASS |
| Expiry: past `expires_at` refused; `expires_in_days` 7 sets `expires_at`; a key 4 s from expiry: 200, then 401 `token_expired` | PASS |
| Auth on: no key 401, unknown key 401; 5 wrong keys 401 then 429 `too_many_failed_auth` with `Retry-After`; a valid API key from that address refused during the block; the session token passes | PASS |
| Access log: `bad_key`, `rate_limited`, `source_denied`, `scope_denied`, `expired` lines; filter by result; `security.summary` lists both addresses | PASS |
| Alerts: `rate_limited`, `new_ip`, `expires_soon`, `security.alert` events, `alerts_read`; CLI `token list`, `token show --all`, `security alerts` | PASS |
| `bad_key_burst` alert after 15 wrong keys in one minute with `failed_auth_per_minute` 5 | FAIL, bug 2 |
| No key text in `access.jsonl`, alerts, key usage or the server log | PASS |
| Run 113's own `live.py` on a fresh home | same lines as run 113's pass 1 (`keys_live113.out`) |

## Bugs found (not fixed in this run)

1. **`cluaiz model set-chat` accepts a model that is not installed.**
   `CLUAIZ_HOME=<home with qwen3-0.6b> cluaiz model set-chat no-such-model` prints `Active chat model: no-such-model`,
   exit 0 (`cli_all.out`, the FAIL line). After it, `cluaiz agent "..."` stops with "no default chat model: pass -m
   <model>" (seen in the first CLI pass). The handler at `cmd/src/main.rs:577-579` saves the id without checking the
   registry.
2. **(branch) No `bad_key_burst` alert when `failed_auth_per_minute` is below `alert_bad_keys_per_minute`.**
   Auth on, `auth.rate_limit` `{"enabled": true, "failed_auth_per_minute": 5}`, `alert_bad_keys_per_minute` default
   10. 15 wrong keys from 127.0.0.1 within a minute: 401 x5, then 429 x10. The access log counts the blocked ones as
   `rate_limited`, not `bad_key` (whole home: `bad_key` 11, `rate_limited` 16), so the burst count stays under 10 and
   only `expires_soon` and `new_ip` alerts exist (`keys_phase2.out`). A blocked flood raises no burst alert. With the
   defaults (20 and 10) it fires (run 113 pass 2, limit 12).

## Other findings

- `test/cep/journeys.py` calls `chat.import_app` (removed); `test/cep/wave_b/journey_home.py` wants `<seed>/engine/config`.
  Both scripts are older than the code and need an update before they can run.
- With auth off, a request that sends a wrong or rotated-out key gets HTTP 200 with an empty model list
  (`{"object": "list", "data": []}`, `keys_phase1.out`), while a request without a key gets the full list.
- `users.switch` to an organisation marked for deletion answers `{"working_org": "org_u_owner"}` with no error
  (`orgs.out`). Its page says an organisation being deleted is not a working organisation; the reply does not say
  why the switch did not happen.
- An admin may mark an organisation for deletion (the `orgs.delete` page says admins), so any admin can start
  deleting an organisation the owner created.
- Registry tools: `skills/video-editor` is only in the local cluaiz-tools working tree, not on GitHub, so it was
  left out (11 skills). The MCP servers `everything` and `context7` need Node 20 or later (Node 18 on Ubuntu 24.04:
  `crypto is not defined`); Node 22 was used. `browser` (agent-browser 0.41.2) cannot start Chrome on this VM even
  outside the Engine after `agent-browser install --with-deps`; its hint is `--args "--no-sandbox"`, which the
  registry entry does not pass.
- Installing 13 of the 24 tools waits for one approval each (`approvals.list`, method `install:<kind>:<name>`),
  skills too; the test approved each one.

## Not covered

- The App, GPU paths, Postgres / MariaDB / MongoDB / S3 stores (run 108), the native pipe.
- `cluaiz pull` only for the embedding models; `self update` / `self uninstall` only with `-h`.

## Rerun

On a VM with `~/r112/src` at main and the branch in `~/r114/ks`: `bash scripts/run114.sh <step>` for
`cep journeys tools cli ops orgs embed`, `ladder <slots>`, `edge <slots>`, `soak <slots> <users> <minutes>`, `units`,
`keys`. Node 22 in `~/node22`, `uvx`, `tesseract-ocr`, `python3-pil` and `bubblewrap` installed. Earlier attempts of
a step are kept as `*_attempt*.out` (tools: install first read as synchronous, then MCP paths outside the filesystem
root; keys: the 5-key limit; orgs: the admin's delete ended the switch test).
