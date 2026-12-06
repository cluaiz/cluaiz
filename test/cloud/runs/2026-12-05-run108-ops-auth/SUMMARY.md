# Run 108 (2026-12-05): operations and team access (plan P5, P6)

GCP `e2-standard-8` (8 vCPU, 32 GB), Ubuntu 24.04, release CPU build (`--no-default-features`) of the
working tree over commit 3fe21415 with the stream split (run 106) and llama.cpp fork 96b0cfb2 (the fork
update a1041d66 failed to link on that VM, see run 106; run 109 found the cause was a stale target folder). Servers on the VM: Postgres 16, MariaDB 10.11,
MongoDB 8, moto (S3). Isolated homes under `/tmp/cluaiz-run108`, ports 8011 and 8012. Chat model:
Qwen3-0.6B Q4_K_M. Three passes; each pass fixed what the one before found.

## Final pass (`raw/out108c`)

| Test | Result |
|---|---|
| End to end (`scripts/e2e_ops_auth.py`) | 15 checks, 0 failed |
| Store tests `memory::` on Postgres, MariaDB, MongoDB, S3 (conformance, embeddings lifecycle, two writers on Postgres) | 62 passed, 1 failed: `outbox::test_outbox_store_conformance`, fixed after this pass (below) |
| Unit `cluaiz-agents` + `cluaiz-core` | 236 passed, the same 1 failed |
| Unit `cluaiz-api` | 120 passed, 1 ignored |
| CEP docs from the registry (`cep_docs`) | passed |
| `outbox` tests 8 times after the fix (`raw/out108c/outbox_repeat_after_fix.out`) | 6 passed each time |

End to end, in numbers:

- `system.backup` wrote 8 files (4,066 bytes); after the sessions folder was deleted, `cluaiz restore`
  put back 8 files and kept the old `memory/` and `config/` as `*.before-restore-<time>`;
  `sessions.messages` equal to before; restore refused while the server answered.
- `usage.get` after two chats: `u_owner, qwen3-0.6b, 2 requests, 31 input tokens, 25 output tokens,
  582 ms`, as JSON and CSV; an upside-down range refused.
- Viewer `u_token_bob` in organisation Acme: read the session shared with the organisation; a write
  method answered `-32002` (needs `write`); a chat answered HTTP 403 `read_only`.
- OpenID Connect against a local issuer (discovery + JWKS, a fresh 2048-bit RSA key, tokens signed with
  `openssl dgst -sha256`): a good token was the user `u_oidc_976deecc3a29b2d2`; an expired token and one
  for another audience were not.
- Two Engines (ports 8011 and 8012) on one Postgres, 30 messages each into one session at once: 60
  messages stored once, seqs 1..n with no gap or repeat.

## Found and fixed in this run

| Found | Fix |
|---|---|
| Two Engines on one database lost messages (pass 1: 31 of 60): each Engine's outbox numbered events locally and sent them with `put_events`, which skips seqs the store already holds | the outbox sends with `append` and the events' own ids: the store numbers them after its last event and skips an id it holds (a cut send); `Generic::append` numbers again when the (session, seq) key refuses an insert (`SEQ_RETRIES` 8) |
| Two backups in one millisecond had one name (unit test on Linux) | the name ends with 6 random letters |
| `outbox::test_outbox_store_conformance` failed now and then on Linux, also without this run's changes (probe in pass 3): `set_header` read the store's header before the sender's sync | `set_header` takes the store's last seq too |
| `system.backup` and `usage.get` pages had no hand-written part | written |

## Rerun

`scripts/run108c_vm.sh` on the build VM with the working tree as `wt3.tgz`.
