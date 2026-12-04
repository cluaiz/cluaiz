# Run 98: a deleted organisation is removed after its own date

Date: 2026-12-04. Machine: Windows 11 laptop, debug build (`cargo build -p cmd`), isolated
`CLUAIZ_HOME` on port 8011, no model needed.

## What changed

- `orgs.delete` already marked an organisation with `deleting_after` from its own
  `delete_after_days` setting (default 30). Nothing removed it afterwards.
- The server now runs `orgs::removal_job` at start and every hour: for each organisation whose
  `deleting_after` has passed (`directory::orgs_due`) it removes every session of the org through the
  same code as `sessions.delete` (now the shared `memory::delete_session`: log, ledger, saved KV, Chat
  Map, folder with agents and blobs), then the org folder (`directory::remove_org`). Users stay; a
  user whose active org it was goes back to the personal one. When a session cannot be removed the
  org is kept and the next check tries again.

## Results

| Test | Result |
| --- | --- |
| `scripts/e2e_org_removal.py before`: `org_gone` (`delete_after_days: 0`) and `org_kept` (default), each with a session that has a message and an agent; both deleted | `org_gone` `deleting_after` = now, `org_kept` = 30 days on; 2 PASS (`before.out`) |
| Server restarted, `scripts/e2e_org_removal.py after` | log: `[Orgs] org_gone removed after its deletion date (1 sessions)` (`serve_orgs.log`); org_gone folder and session (with its agent) gone; org_kept and its session kept; user `u_owner` kept; `sessions.list` shows only `s_org_kept`. 6 PASS, 0 FAIL (`after.out`) |
| `cargo test -p cluaiz-agents --lib directory` | 1 passed (adds: due only after the org's own date, removal keeps users and resets the active org) |

Rerun: `CLUAIZ_HOME=<test home> CLUAIZ_PORT=8011 cluaiz serve`, run `before`, restart the server,
run `after`.

## Not done

- The plan's export of the organisation at `orgs.delete` (an archive to keep) is not made.
- Database stores: the sessions are removed through each session's own store, but the org record
  in a database store (records sync) was not checked in this run; only the file store.
