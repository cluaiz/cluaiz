# Run 130: API keys after the last key is removed (2026-12-10)

Local Windows, `cluaiz-keys` after 4338e775 plus the `api/src/auth.rs` change of the same day.
Isolated `CLUAIZ_HOME`, `CLUAIZ_PORT=8011`, `cluaiz serve`, debug build (`cargo build -p cmd`).

## What was checked

1. Removing the last key (`tokens.revoke`, `cluaiz token remove`) leaves `api_auth.required` as it was.
2. A Bearer value that matches no key (wrong, revoked) gets 401 also while authentication is off.
   Before the change it passed as the owner.
3. Requests without a key and the session token are unchanged. `/health` stays open.

## Results

Raw lines: `results/live.txt`. With authentication on, after the last key was revoked:
revoked key 401, no key 401, session token 200, `api_auth_required` true. With authentication off:
wrong key 401, no key 200, session token 200.

Unit and contract tests: `cargo test -p cluaiz-api --lib` 138 passed, `--test cep_system_contract`
4 passed, `--test cep_docs` 1 passed. `test/media_regression/artifact_acceptance.rs:508` does not
compile (`pdf_render::with_document` arguments changed); it was broken before this run.

## Rerun

Build, start `cluaiz serve` with a fresh `CLUAIZ_HOME` and `CLUAIZ_PORT=8011`, then
`python -I scripts/auth_check.py <home>`. For the second script stop the server, run
`cluaiz token create --name ci-bot`, save the printed key to `<home>/../auth-k`, start the server and run
`python -I scripts/auth_on.py <home>` from the scripts folder.
