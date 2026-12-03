# Run 94: automations in projects, runs as sessions

Date: 2026-12-03. Machine: Windows 11 laptop, debug build (`cargo build -p cmd`).

## What changed

- Automations live only in projects: `<project>/.agents/automations/<name>.yaml` (or `.json`). The
  user-level `~/.cluaiz/flows/` folder and the project `.agents/flows/` folder are gone. With no
  project chosen, the default workspace `~/.cluaiz/workspace` holds them.
- Each automation has a session `auto_<project key>_<name>` (kind `automation`); its `state/` holds
  the owner's settings, `changed`/`previous` values, idempotency keys and trigger state. Each run
  is a session inside it, `auto_<key>_<name>/runs/<run_id>` (kind `run`): the header holds the run
  record, the events the run's events, the folder `files/`. `run.json`, `journal.jsonl`,
  `flow.json` and `trigger.json` are gone. The project key is the first 8 hex characters of
  sha256 of the project folder (lower case, `/`).
- `flows.*` became `automations.*`; the format line is `automation: cluaiz.automation/1`; error
  types `automation_not_found`, `invalid_automation`, `automation_exists`, `automation_running`;
  events `automation.finished` / `automation.failed`; run records name `automation`, `project`,
  `hash`, `folder`; the CLI is `cluaiz automation`; the `scope` parameter is gone.

## Results

| Test | Result |
| --- | --- |
| `cargo test -p cluaiz-automation` | unit 72, docs examples 1, ease 6, power 19, runner 20: all passed |
| `cargo test -p cmd automations` | 1 passed |
| `scripts/e2e_automations.py` on an isolated home, port 8011 | 15 checks, 0 failed (save into the project, old method gone, run is a session, events read with `sessions.events`, a run in a 60 s wait goes on after the server is stopped and started again: `attempt` 1, succeeded; remove takes its runs) |
| CEP docs check (`cep_docs.py check`) | 152 files, 0 differ |
| Owner's home: `scripts/move_flows_to_automations.py` dry run, then `--apply` | 2 automations (`ab`, `new-flow`), 7 runs, 28 events moved; backup `~/.cluaiz-flows-backup-20261203-135825`; `~/.cluaiz/flows` removed |
| Owner's home, port 8000: `scripts/real_automations.py` | 5 checks, 0 failed: both automations listed, 7 moved runs listed, a moved run reads with its step and trigger, a new run by hand succeeded, 8 runs after it |

## How to rerun

```text
CLUAIZ_HOME=<test home> CLUAIZ_PORT=8011 cluaiz serve
CLUAIZ_HOME=<test home> AUTO_PROJECT=<project folder> python scripts/e2e_automations.py before
# stop the server while the `pause` run waits, start it again
CLUAIZ_HOME=<test home> AUTO_PROJECT=<project folder> python scripts/e2e_automations.py after
```

The scripts import `cep.py` (a small CEP client: `cep(method, params)`, `check(name, ok)`) from the
same folder as the test scripts used for runs 92 and 93.

## Not done in this run

- Triggers listen only for the automations of the workspace that was current when the server
  started; automations of other projects run by hand.
- Internal Rust names still say `flow` in places (local variables, `RunRecord.flow` with the JSON
  name `automation`, the chat ledger's `offered_flows`); the public names are all `automation`.
- `cargo test -p cluaiz-api` was not run (it builds the native backend); the changed test there is
  the function name of an automation tool.
