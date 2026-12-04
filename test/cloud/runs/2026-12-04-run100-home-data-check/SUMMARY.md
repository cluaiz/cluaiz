# Run 100: the owner's home checked for old data formats (plan step 11), move script dry run

Date: 2026-12-04. Read only on the owner's home (`~/.cluaiz`, nothing written); the script was
applied only to a copy in an isolated test home.

## What the owner's home holds (read only)

| Item | Found | Old format? |
| --- | --- | --- |
| `config/settings.json` | key `chat_memory` (`enabled true, 5 GB, 30 days`) | yes: the key is `session_kv` since run 99; without the move the defaults (the same values) apply |
| Saved KV records `memory/sessions/*/kv/memory.json` | 20 records, 1,715,874,125 bytes, all with `chat_id` | yes: since run 99 they are neither restored nor listed by `kv.status` until moved |
| Events `memory/sessions/**/events.jsonl` | 807 events in 75 logs; 799 without `author` | yes for 557 of them: messages, app messages, tool calls and results written before authors existed; summaries, enrichments, automation run steps and one retraction have no author by design |
| Session headers | 78 headers, 76 without `kind` | no: a missing `kind` means `chat` (`store.rs`) |
| Session folders without a header | `s_agents_2308a9`, `s_agents_31ec38`, `s_agents_787d37` (only an `agents/` folder) | not a format: left over from the agents live test of step 6; not changed by the script (for the owner to delete) |
| Automations `memory/sessions/auto_*` | `auto_225d743c_ab`, `auto_225d743c_new-flow` with `state/` and `runs/` | no: the current layout (`automation/host/src/runs.rs`) |
| `memory/users`, `orgs`, `activity`, `routes.json` | `u_owner`, `org_u_owner`, 2026-12 days | no |
| No `flows/`, `kv_cache/`, `memory/chats`, `memory/blobs`, `.zst` segments | - | - |

## Script

`scripts/move_home_data.py <home>`: dry run by default. `--apply --backup <folder>` copies each file
it changes first, then writes (temp file + rename). Moves `chat_memory` -> `session_kv`, KV record
`chat_id` -> `session_id`, and adds `author` (`{user: u_owner}` for user messages, `{agent: main}`
for assistant / tool messages and tool steps; the model of old events is not known).

| Test | Result |
| --- | --- |
| Dry run on the owner's home (`dry_run_owner_home.out`) | 95 files to change: settings 1, KV records 20, event logs 74 (557 events); nothing changed |
| `--apply` on a copy (settings, headers, events, KV records; `apply_copy.out`) | 95 files changed, backup made |
| Dry run again on the copy (`rerun_after_apply.out`) | 0 files to change (a second run changes nothing) |
| `cluaiz serve` (debug build) on the copy, port 8011 (`copy_server_check.out`) | `kv.status` lists all 20 sessions with a saved KV; `sessions.list` 78 |

## Not done

- The real run on the owner's home (needs the owner's yes; stop the port-8000 server, then
  `python move_home_data.py ~/.cluaiz --apply --backup <folder>`).
- The 3 header-less `s_agents_*` folders are not removed.
