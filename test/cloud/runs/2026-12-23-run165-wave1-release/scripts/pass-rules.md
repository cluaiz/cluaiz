# Run 165: PASS rules, written before any test ran

| Test | PASS rule |
|---|---|
| T0a `npm ci` | exit 0 on a clean clone of the App commit |
| T0b release build | `cargo build --release -p cmd` exits 0; `cluaiz --version` prints the version of the root `Cargo.toml` |
| T1 SQL read node | fresh home, no `.cache/tools_list.json` before the save; `automations.save` succeeds without `unknown_node`; the run returns exactly 100 rows with `truncated: true` (row cap kept) |
| T1 MongoDB find node | same save rule; the run returns fixture040 documents, not an error |
| T2a browser flow | `agent_browser_open` + `agent_browser_get_text` on `https://www.iana.org/` succeed; the text holds "Domain Names" and "Internet Assigned Numbers Authority"; 0 `os error 30` in the journal and `server.log` |
| T2b sandbox tests | unit tests and `os_sandbox_real` all pass; PASS lines for "the runtime folder is writable", "no session bus variable", "the host runtime folder is empty" |
| T2c servers and shell | sql-database, mongodb and browser each run under `bwrap` with `/run/user` masked and answer a call; one agent shell command runs under `bwrap` and answers |
| T3 E4 | `installed.cjs` gets past its model step (`approvedIds.size`, both titles, the /about URL) with `phi-4-mini`. It must then stop at the missing refund fixture |
| T3 E5 | BLOCKED (no fixture chosen) |
| T3 E3 | `cargo test -p cluaiz-api --no-default-features --test cep_docs` passes |
| T4a App screens | `STATUS PASS`, 107 or more checks, 0 page errors, no request to `*:8000` |
| T4b wrong Chrome path | exits non-zero; no Engine or Vite process of the script is left |
| T5 | see below; each flow once with Groq and once with Gemini |
| T6 | the Run 164 result for each node on the release build; the sentinel secret 0 times in all files |

## T5 pages, questions and answers (fixed before the run)

The brief names a refund fixture site; none was chosen, so stable public pages stand in for it.

| Flow | Page | Question | Expected answer |
|---|---|---|---|
| A: `web_crawl` of `https://www.iana.org/` (depth 1, 3 pages), then `web_fetch` of the page, then `ask` | `https://www.iana.org/domains/root/db/aaa.html` | Since which date is the .aaa domain delegated ("Delegated since")? | `2015-08-28` (the page also holds 2015-08-26, the report date: a wrong answer) |
| B: one `agent` step that may call `web_fetch` | `https://www.iana.org/domains/root/db/museum.html` | What is the date of the IANA Report on Establishment of the .MUSEUM Top-Level Domain? | `2001-10-30` |

PASS for a flow: the run succeeds, the output holds the expected date and no other date, and for flow B
the record shows a successful `web_fetch` of the page. A control `web_fetch` must hold the expected date
first; if not, the case is BLOCKED, not a model failure. A rate limit is waited out (retry-after, else 65 s)
and the flow is sent once more; both attempts are kept.
