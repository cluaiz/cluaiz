# Run 165: release build and Wave 1 fixes (2026-12-23)

- **Machine:** `<vps>` (`cluaiz-32gb`, us-central1-c, `g2-standard-8`), NVIDIA L4 23034 MiB, driver 620.70.06, Debian 13, kernel 6.12.118, bubblewrap 0.12.0. Every test ran on this machine. The L4 started on the first try.
- **Commits** (`results/commit.txt`): Engine `fcb36002015044591c7d58f4dae896c061f5aafb`, tools `5ceece481eeaa8726696b1ef40ac7c4d64d575db`, App `1bb6479f7f435f14f98f7a9d9a97cc53066fcdd8`, llama.cpp `066fed9d2b6d` (as pinned).
- **Build** (`results/inputs.txt`): `cargo build --release -p cmd` with CUDA, 2508 s, exe 103,338,624 bytes, SHA-256 `2aba7131bfe8cdfac4483d38fef7116ae9172e70bb89196592112f9416565532`.
- **Setup:** isolated homes under `~/r165/homes`, port 8011, fixture040 PostgreSQL and MongoDB from Run 163, Node 22.15.0, agent-browser 0.41.2, Chrome for Testing 159.0.8154.112.
- **Models:** `phi-4-mini-instruct-gguf-Q4_K_M`, `qwen3.5-4b-gguf-Q4_K_M` (shell check), `groq/qwen/qwen3.8-27b`, `gemini/gemini-3.5-flash`.
- **VM time:** 3.85 hours (19:59 to 23:50 UTC), of which about 2.5 hours idle: the pipeline ended at 21:09 and work resumed at 23:40.

PASS rules were written before the tests: `scripts/pass-rules.md`. Raw files are under `results/`.

| # | Test | Result | Key numbers | Raw file |
|---|---|---|---|---|
| T0a | App `npm ci`, clean clone | PASS | exit 0, 549 packages, 30 s | `npm_ci.log` |
| T0b | Release build, `--version` | PASS | exit 0; `cluaiz 0.3.0 (beta)`, same as the root `Cargo.toml` | `engine_build_release.log`, `inputs.txt` |
| T1a | `mcp:sql-database/execute_sql` saved on a fresh home | PASS | save accepted; fixture row returned; cap query: 100 rows, `truncated: true` | `sql/run.log`, `sql/*.json` |
| T1b | `mcp:mongodb/find` saved on a fresh home | PASS | save accepted; 5 fixture documents | `nodes/journals/09-mongodb_find.json` |
| T2a | Browser flow on `https://www.iana.org/` in `bwrap` | PASS | page text returned (3603 characters of JSON), 0 `os error 30` | `nodes/journals/06-browser.json`, `nodes/server.log` |
| T2b | `os_sandbox` unit tests and `os_sandbox_real` | PASS | 35 / 35 and 2 / 2; the three named lines print PASS | `cargo/os_sandbox_unit.log`, `cargo/os_sandbox_real.log` |
| T2c | MCP servers and one agent shell command under `bwrap` | PASS | sql-database, mongodb, browser and the shell all answer; `/run/user` empty inside | `nodes/bwrap_watch.json`, `shell/agent.json` |
| T3 E4 | `installed.cjs` with `phi-4-mini` | **FAIL** | 2 / 2 runs: approval timed out after 120 s | `t3/model-case.json`, `t3/installed-router.log`, `t3_repeat/` |
| T3 E5 | `refund.cjs` | BLOCKED | no fixture chosen | - |
| T3 E3 | `cep_docs` | PASS | 1 / 1 | `cargo/cep_docs.log` |
| T4a | App screens, unmodified script | PASS | `STATUS PASS 107 checks`, 0 page errors, 19 screenshots; 0 requests reached port 8000 | `t4/app_screens.log`, `t4/results.json` |
| T4b | App screens with a wrong Chrome path | PASS | exit 1, 0 processes left | `t4/wrong_chrome.log`, `t4/run.log` |
| T5 A | Groq: crawl, read, `ask` | PASS | `2015-08-28`; 3972 ms; 726 + 11 tokens | `t5/groq-flow-A-attempt1.json` |
| T5 B | Groq: `agent` with `web_fetch` | PASS | `2001-10-30`; 1 tool call; 2751 ms; 1915 + 63 tokens | `t5/groq-flow-B-attempt1.json` |
| T5 A | Gemini: crawl, read, `ask` | PASS | `2015-08-28`; 4271 ms; 718 + 189 tokens | `t5/gemini-flow-A-attempt1.json` |
| T5 B | Gemini: `agent` with `web_fetch` | **FAIL** | 2 / 2 runs: provider error 400, missing `thought_signature` | `t5/gemini-flow-B-attempt1.json`, `t5_repeat/` |
| T6 | Run 164 T2 nodes on the release build | PASS | 8 / 8 nodes as in Run 164; sentinel secret in 0 files | `nodes/t2_summary.json`, `nodes/run.log` |

## Notes per test

- **T1.** Before any tool call, with no `tools_list.json`, `tools.list` shows 1 function each for `sql-database` and `mongodb` and 25 for `browser` (Run 164: 0). The counts are the same after the runs (`nodes/journals/00a`, `00b`, `00c`).
- **T1a script fault.** `nodes/t2_summary.json` lists `sql_read_postgres` as FAIL. The flow itself was saved and succeeded; the script looked for the rows in `outputs.content` and expected 100 rows of a table that holds 1. `scripts/sql_cap.cjs` repeats the case on another fresh home with the right shape and a 150-row query. The rule (exactly 100 rows, `truncated: true`) is unchanged.
- **T2c.** `scripts/bwrap_watch.py` records flags of running `bwrap` processes. It caught the three servers, each with the `/run/user` mask and nothing inside. The shell command was too short for it, so that proof is the command's own output: runtime folder `/tmp/runtime`, 0 entries in the host runtime folder (3 on the host), root mounted `ro` (`rw` on the host), no bus variable (`shell/host.txt`).
- **T2c first attempt.** `shell_attempt1/` failed with "model is not installed": the script started the agent on a fresh home without a server. With a server started first, the model is listed and the check passes.
- **T4.** The script is git-ignored, so the laptop file was copied as it is: SHA-256 `e5e80c5a666095be1f582879785574b0210204d621b08091698e0b2784913de3`. The App tried port 8000 41 times and the script blocked each one. Seven Chrome processes were still closing right after the full run; the later count was 0.
- **T5.** No refund site was chosen, so two public IANA pages stand in for it. The pages, questions and answers were fixed before the run in `scripts/pass-rules.md`. Control fetches held both answers.
- **Keys.** Copied with scp, mode 600, read into environment variables inside the script, deleted at 23:44 UTC (`keys_deleted.txt`). 0 result files hold a key.

## Bugs found

1. **`/v1/chat/completions` drops Gemini's `thought_signature` from `tool_calls`, so a Gemini `agent` step fails after its first tool call.**
   - Error: `gemini answered 400: Function call is missing a thought_signature in functionCall parts.` (HTTP 502, `provider_error`).
   - Proof outside automations: `t5_repeat/probe.log`. The non-streaming answer's call has only `id`, `type` and `function`; sending that call back with its result gives the same 400.
   - Where: `automation/core/src/run/agent.rs:284` sends back `answer.tool_calls`, which `automation/host/src/engine.rs:276` takes from that answer. The answer's calls are written at `api/src/handlers/chat/non_streaming.rs:77`. The exact line that drops the field was not traced. Any API client that runs its own tools with a Gemini model through this route, without streaming, gets the same error; streaming was not tested.
2. **E4 still fails, one step later than in Run 163.**
   - `load_tool("web-crawl")` now works (`ok: true`) and the model asks for `web_crawl` with the right `crawl_url`, `max_pages` and `depth`. It adds five more arguments, among them a made-up `sitemap_url` and `include_paths`.
   - The script approves only the four expected argument names, so the approval times out after 120 s and `assert(!reply.error && approvedIds.size)` fails. Both runs asked for identical arguments.
   - After the timeout the model reports invented page titles ("IANA Home Page" twice).
   - Whether the crawl would work with these arguments is unknown: it was never approved.

## Open

- E5 `refund.cjs` and the refund site for T5: blocked until a fixture is chosen.
- `prepare-and-check.sh` was not run as a whole: it needs the refund fixture first and builds the dev profile. `installed.cjs` ran through `server.cjs` on the release exe.
- Streaming tool calls with Gemini, and Gemini `ask` steps with `tools`: not tested.

## Script faults fixed during the run

- Build attempt 1 failed (`No CMAKE_CUDA_COMPILER could be found`): `env.sh` left `/usr/local/cuda/bin` out of `PATH` (`engine_build_release_attempt1.log`).
- `sql_cap.cjs` and the `run_shell.sh` change, as described above.
- The disk was 99% full, so Cargo's build folders were in `/dev/shm`.
- `t3_repeat/` keeps the model case only; its other files repeat `t3/`.

## How to rerun

On the VM, with `scripts/` in `~/r165/scripts`, the three git bundles and the App script in `~/r165`, `fixture.env` holding the `QA040_*_DSN` lines, and the two key files in `~/r165/keys` (mode 600):

```bash
bash ~/r165/scripts/t0_setup.sh
nohup bash ~/r165/scripts/pipeline.sh > ~/r165/pipe_outer.log 2>&1 &   # STEPS="run_t4 run_sql" runs only those
```

`repeat.sh` holds the repeats of the failed cases and the Gemini probe.

## Final VM status

`results/shutdown.txt`: `cluaiz-32gb` TERMINATED. `cluaiz-r104` was RUNNING at that time; this run did not start it.
