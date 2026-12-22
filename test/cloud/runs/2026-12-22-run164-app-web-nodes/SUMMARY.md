# Run 164: App "Web and data" nodes against Engine 0.4.0 tools (2026-12-22)

- **Machine:** `<vps>` (`us-central1-c`, `g2-standard-8`, NVIDIA L4 24 GB, Debian GNU/Linux 13, `fixture040` PostgreSQL `15432`, MySQL `13306`, MongoDB `27017` reused from Run 163)
- **VM hours:** ~1.9 hours active Run 164 execution (`11:42Z` -> `13:38Z`; VM was already `RUNNING` from Run 163 and stopped to `TERMINATED` in `results/shutdown.txt`)
- **Commits (`results/commit.txt`):**
  - `cluaiz-app` `main`: `a20549a523ac45cb85cdada6d0930d8c395e6de8` (`docs(automation): web and data nodes, connections and approvals`)
  - Run 163 Engine `main`: `8749705e7aace7b6a212f3d2f8f0810e3ecaeb1d` (binary: `target/debug/cluaiz` SHA-256 `cfc17646c663b7bc86cc75fe76d39616c3485010d12eb0ca738b4a2e0e635ea3`, no rebuild; note Run 163 built dev profile, not release)
  - Run 163 Tools `main`: `d7549f546ced5a5eb51b2884f9c703ae84ee05d9` (`cluaiz_plugin_http_request.wasm` `48e5357b...`, `cluaiz_plugin_web_search.wasm` `2b1a9c72...`)
- **Runtime tools (`results/inputs.txt`):** Node `v22.15.0` (`c43f3f73...`), `agent-browser 0.41.2` (`c4351f38...`), Chrome for Testing `159.0.8154.112` (`24768d36...`), isolated home `/home/<user>/r164/home`, port `8011`
- **Models used:** None (Groq and Gemini API keys missing; see Open)

## Results

| # | Test | PASS/FAIL | Key numbers | Raw file |
|---|---|---|---|---|
| 0 | App `npm ci` on VM (`cluaiz-app` `a20549a5`) | FAIL | `exit=1`; 10 workspace packages missing from lockfile (`npm install --no-package-lock` + `npm run build:extensions` succeeded in fallback) | `results/npm_ci.log`, `results/build_extensions.log` |
| T1a | App `automation-web-nodes-browser.cjs` unmodified on Linux | FAIL | `exit=1` after 8 checks (`ENOENT`: hardcoded `C:/Program Files/Google/Chrome/Application/chrome.exe`) | `results/t1_literal.log` |
| T1b | App UI acceptance on VM Linux Chrome + Vite + Run 163 Engine | PASS | `107` checks passed, `0` page errors, `0` leaked `:8000` requests, `19` screenshots | `results/t1_linux.log`, `results/t1_results.json`, `results/t1_screenshots/` |
| T2.1 | `web_fetch` YAML with `selector` and `fields` (`https://www.iana.org/`) | PASS | `19384 ms`, `status=succeeded`, `items=1`, extracted `Domain Names` + `/about` | `results/t2/t2_summary.json`, `results/t2/journals/01-web_fetch.json` |
| T2.2 | `web_discover` YAML (`https://www.iana.org/`) | PASS | `19137 ms`, `status=succeeded`, listed IANA links | `results/t2/t2_summary.json`, `results/t2/journals/02-web_discover.json` |
| T2.3 | `web_crawl` YAML (`depth: 1`, `max_pages: 3`, `https://www.iana.org/`) | PASS | `19461 ms`, `status=succeeded`, `pageCount=3` (`/`, `/about`, `/domains`) | `results/t2/t2_summary.json`, `results/t2/journals/03-web_crawl.json` |
| T2.4 | `http_request` public `GET https://httpbingo.org/get` | PASS | `5726 ms`, `status=succeeded`, `http_status=200`, `sawPending=false` (no approval asked) | `results/t2/t2_summary.json`, `results/t2/journals/04-http_public_get.json` |
| T2.5 | `http_request` with App `connection:` (`/bearer`, `/status/200`, deny, sentinel leak check) | PASS | `12847 ms`; `/bearer` approved -> `private_response` (secret-reflection block); `/status/200` approved -> `200`; rejected -> `approval_rejected`; `0` sentinel leaks | `results/t2/t2_summary.json`, `results/t2/journals/05a-http_connection_bearer_reflection.json`, `05b-http_connection_approve_200.json`, `05c-http_connection_reject.json` |
| T2.6 | `mcp:browser` (`agent_browser_open` + read) | FAIL | `2578 ms`, `-32010`: `Failed to create socket directory: Read-only file system (os error 30)` inside Linux `bwrap` | `results/t2/t2_summary.json`, `results/t2/journals/06a-browser-warmup-call.json` |
| T2.7 | `mcp:sql-database/execute_sql` read YAML (Postgres `fixture040`) | FAIL | `23 ms`, `-32602` on `automations.save`: `unknown_node` (`mcp:sql-database/execute_sql` not listed; `fnCount=0` even after `tools.call` + `tools.list`) | `results/t2/t2_summary.json`, `results/t2/journals/00c-tools-and-nodes-after-enable.json` |
| T2.8 | `mcp:sql-database-write/execute_sql` approved write YAML (`UPDATE fixture_items WHERE id = 1`) | PASS | `10505 ms`, waited for approval, `approved=true`, verified DB row unchanged before approval and updated after; earlier `INSERT` in `t2_attempt1` failed as expected (`fixture040_rw` lacks `INSERT` privilege) | `results/t2/t2_summary.json`, `results/t2/journals/08-sql_write.json`, `results/t2_attempt1/journals/08-sql_write.json` |
| T2.9 | `mcp:mongodb/find` read YAML (`connectionId: preconfigured`, `fixture040`) | FAIL | `19 ms`, `-32602` on `automations.save`: `unknown_node` (`mcp:mongodb/find` not listed; `fnCount=0`); direct `tools.call` warmup required indexed filter `{ _id: { $gte: "" } }` due to `--indexCheck` | `results/t2/t2_summary.json`, `results/t2/journals/00c-tools-and-nodes-after-enable.json`, `results/t2/server.log`, `scripts/t2_real_nodes.cjs` |
| T2.10 | `mcp:mongodb-write/insert-many` approved write YAML | PASS | `18285 ms`, waited for approval, `approved=true`, synthetic doc verified via `mongodb/find` | `results/t2/t2_summary.json`, `results/t2/journals/10-mongodb_insert_many.json` |
| T2.11 | Cross-project `run:` step (`project: projB`, `wait: true`) | PASS | `386 ms`, `status=succeeded`, `outputs.greeting="hi run164"`, child run recorded in `projB` | `results/t2/t2_summary.json`, `results/t2/journals/11-cross_project_run.json` |
| T3 | Groq and Gemini crawl + refund + ask + agent flow | BLOCKED (NOT RUN) | Groq and Gemini API keys not present on laptop env, workspace `.env`, or VM `.cluaiz/config/.env` | `results/t3_key_check.log` |

## Test notes

- **T1 (`automation-web-nodes-browser.cjs`):** Unmodified execution stopped at line 79 (`Error: spawn C:/Program Files/Google/Chrome/Application/chrome.exe ENOENT`) and left child Engine/Vite processes orphaned because Node exited on the unhandled spawn `error` event. Running the same script on Linux Chrome (`chrome-159.0.8154.112`, `--no-sandbox`, after fallback `npm install --no-package-lock` and `npm run build:extensions` for `@cluaiz/ui/dist`) passed all 107 assertions (`results/t1_results.json`) with 0 page errors and 19 PNG screenshots saved.
- **T2 (`t2_real_nodes.cjs`):** Saved YAML files via `automations.save` (`format: "yaml"`, `enable: true`) using the `webNodes.ts` / `webnodes.yaml` shapes against isolated `/home/<user>/r164/home` on port `8011`. Note that Run 163's `httpbingo.org/base64` refund URL still returns HTTP 400 (`results/t2/journals/00-r163-httpbingo-refund-check.json`), so `https://www.iana.org/` was used for the live web nodes. Also, `https://httpbingo.org/bearer` reflects the bearer secret in its JSON response, so Engine 0.4.0's secret-reflection filter blocks returning the body (`code: "private_response"`); `https://httpbingo.org/status/200` proved HTTP `200` after approval and `approval_rejected` after reject, with `0` occurrences of the sentinel secret across all saved files and `server.log`.

## Bugs found

1. **`cluaiz-app/package-lock.json` out of sync for `npm ci`:**
   - Error: ``npm ci` can only install packages when your package.json and package-lock.json or npm-shrinkwrap.json are in sync... Missing: @cluaiz/<pkg>@0.1.0-alpha.1 from lock file` for 10 workspace packages (`cep`, `chat`, `connect`, `content`, `editor`, `emoji`, `file`, `icon`, `picker`, `preview`).
   - Evidence: `results/npm_ci.log:1-25`.
2. **`cluaiz-app/.agent/automation-web-nodes-browser.cjs:79` hardcodes Windows Chrome path:**
   - Error: `Error: spawn C:/Program Files/Google/Chrome/Application/chrome.exe ENOENT` when run on Linux.
   - Evidence: `results/t1_literal.log:13-35`. Also fresh clones need `npm run build:extensions` so `@cluaiz/ui/dist/*.js` exists before Vite starts (`results/t1_vite.log`, before running `build_extensions`).
3. **`mcp:browser` fails inside Linux Bubblewrap (`bwrap`) sandbox:**
   - Where: `cluaiz/agents/src/execution/os_sandbox.rs:243-250` and `cluaiz-tools/mcp/browser/package.json:157-161` (no writable `AGENT_BROWSER_SOCKET_DIR` / `XDG_RUNTIME_DIR` mapped to `/tmp`).
   - Error: `MCP tool 'agent_browser_open' failed: Failed to create socket directory: Read-only file system (os error 30)` (`code: -32010`).
   - Evidence: `results/t2/journals/06a-browser-warmup-call.json`, `results/t2/t2_summary.json`.
4. **Read-only MCP tools (`sql-database`, `mongodb`, `browser`) cannot be saved in automation YAML before MCP `tools/list` caching:**
   - Where: `cluaiz/automation/host/src/catalog.rs:84-87` and `cluaiz/agents/src/mcp/client.rs:586-608`. `catalog.rs` reads `functions` from `tools.list`, which uses `.cache/tools_list.json` (`client.rs:687`). Enabling settings, calling `tools.call` (`execute_sql` / `find`), and calling `tools.list` never creates `.cache/tools_list.json`, leaving `fnCount: 0` so `automations.save` rejects valid node YAMLs (`mcp:sql-database/execute_sql`, `mcp:mongodb/find`) with `unknown_node` (`-32602`), while write manifests (`sql-database-write`, `mongodb-write`) succeed because their function schemas are embedded statically in `package.json`.
   - Evidence: `results/t2/journals/00c-tools-and-nodes-after-enable.json`, `results/t2/t2_summary.json`, `results/t2/t2_run.log`.
5. **Run 164 brief / Run 163 fixture interaction notes (not new Engine bugs):**
   - Run 163's `httpbingo.org/base64` refund URL still returns HTTP 400 (`results/t2/journals/00-r163-httpbingo-refund-check.json`).
   - Calling `https://httpbingo.org/bearer` returns the echoed bearer secret in JSON, intentionally triggering Engine `private_response` protection (`results/t2/journals/05a-http_connection_bearer_reflection.json`); non-reflecting endpoints like `/status/200` return `http_status: 200` (`05b-http_connection_approve_200.json`).

## Open

- **T3 (Groq and Gemini flow + agent step):** `NOT RUN / BLOCKED` because no Groq or Gemini API keys were present in workspace `.env`, Windows env, or VM `.cluaiz/config/.env`.
- **Release Engine build:** Reused Run 163's existing `target/debug/cluaiz` binary (`cfc17646...`); no release build ran.
- **T2 read-only MCP automation execution:** `sql-database/execute_sql`, `mongodb/find`, and `browser` automation runs remain `FAIL` until Engine populates `.cache/tools_list.json` (or static schemas) and maps a writable socket dir in `/tmp` for `agent-browser` under `bwrap`.

## How to rerun

On an authorized Linux L4 VM with Run 163 tools and `fixture040` PostgreSQL/MongoDB containers running:

```bash
export PATH="$HOME/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
# T1 (after installing cluaiz-app dependencies and building workspace UI dist):
#   export CLUAIZ_ACCEPTANCE_EXE="$HOME/r163/engine/target/debug/cluaiz"
#   node /home/<user>/r164/cluaiz-app/.agent/automation-web-nodes-browser.cjs
# T2 (isolated home ~/r164/home, port 8011):
bash scripts/run_t2.sh
```

## Final VM status (`results/shutdown.txt`)

```text
NAME         ZONE           MACHINE_TYPE   PREEMPTIBLE  NETWORK_IP      NAT_IP        STATUS
cluaiz-l4b   us-central1-a  g2-standard-8               <vps-internal>                TERMINATED
cluaiz-mu-cpu us-central1-a e2-standard-4  true         <vps-internal>                TERMINATED
cluaiz-r104  us-central1-a  e2-standard-8  true         <vps-internal>                TERMINATED
cluaiz-32gb  us-central1-c  g2-standard-8               <vps-internal>                TERMINATED
cluaiz-web   us-central1-c  e2-micro                    <vps-internal>  <web-ip>      RUNNING
```
