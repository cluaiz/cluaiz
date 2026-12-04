# Run 96: terminal agent steps in the session, git activity, outbox delete race

Date: 2026-12-04. Machine: Windows 11 laptop, debug build (`cargo build -p cmd`), model Qwen3-4B
Q4_K_M (local).

## What changed

- `cluaiz agent` logs each request's tool steps in its session as `tool_call` / `tool_result`
  events, written by the main agent with the model, like an App chat. Each generation (tokens,
  time, local or cloud), tool step, file a step names and `git commit` / `git push` a command step
  made is one activity line.
- `activity::git_commands` finds every `git commit` and `git push` in a command, also after other
  commands (`git add a; git commit -m x; git push`). Before, only the first `git` word was looked at,
  so `git add …; git commit …` recorded nothing. The App chat path uses the same function.
- Old names left from the flows rename: the agent's "Flows: saved flow(s)" line, the permission key
  `flow:<name>` (now `automation:<name>`), the capability `flow:run` (now `automation:run`), log and
  comment text, the docs registry slugs `cep-flows-*` (now `cep-automations-*`) and group titles.
- Four broken doc links fixed (`check_docs.py`: 321 pages, 0 problems).
- Outbox: a send of a session deleted meanwhile no longer marks the remote store down.

## Results

| Test | Result |
| --- | --- |
| `cluaiz agent -y -m <qwen3-4b> -p "Create hello.txt … git add hello.txt; git commit -m add-hello; git push origin HEAD"` in a test git repo with a local bare remote, isolated `CLUAIZ_HOME` | exit 0; the remote has the commit; activity (`raw/activity.txt`): 2 `model_call`, 2 `tool_call`, 1 `file_change` (`hello.txt`), `command` `git commit` and `command` `git push`, all naming the session; session events (`raw/events.txt`): `tool_call` / `tool_result` for both steps, author `{agent: main, model}` |
| Same folder, `--continue -p "Which file did you create?"` | answered `hello.txt`: the saved conversation still resumes |
| `cargo test -p cluaiz-agents --lib` | before the outbox fix: `test_outbox_store_conformance` failed in 2 of 5 full runs ("not reachable now"); after: 5 of 5 runs, 215 passed, 2 ignored |
| `cargo test -p cluaiz-automation` | 72 + 1 + 6 + 19 + 20 passed |
| `cargo test -p cmd agent::` | 49 passed |
| `cargo test -p cluaiz-cep` | 22 + 5 passed |
| `python docs/tools/check_docs.py` | 321 pages, 0 problems |

## Not done in this run

- A cloud model through a provider: its activity line has 0 tokens when the provider sends no timings.
- `cargo test -p cluaiz-api` (builds the native backend); the changed lines there are the git
  activity call and the `automation:run` capability name.
- The website keeps its own copy of the docs registry (`src/data/registry.json`) with the old
  `cep-flows-*` slugs; it changes with the website.
