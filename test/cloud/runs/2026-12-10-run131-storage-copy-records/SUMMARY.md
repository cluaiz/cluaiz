# Run 131: storage.copy copies records, not only sessions (2026-12-10)

Local Windows, `cluaiz-keys`, debug build, isolated `CLUAIZ_HOME`, port 8011.

Before this change `storage.copy` and `storage.switch_primary` copied chat sessions only. Notes,
agents, projects, users, organisations and activity stayed behind. Now a whole-store copy also runs
`backends/copy_records.rs`. Raw lines: `results/output.txt`.

- Unit test (child process with its own home): files to SQLite, SQLite to SQLite (all 12 kinds),
  SQLite back to files with an edit made in the database. The kept note, the deleted note's id
  (sequence 2) and the edit all arrived.
- Live: `storage.set_store` (SQLite), `notes.create`, `storage.copy` from `files`: `note: 1,
  note_sequence: 1`.
- `cargo test -p cluaiz-agents --lib` 289 passed; `cluaiz-api --lib` 138, `cep_docs` 1,
  `cep_system_contract` 4 passed.

Not covered: when one side is `files`, project memory, automations, automation runs and prompt
overrides have no native reader and are reported in `records.not_copied`. Postgres, MySQL and
MongoDB were not run here (VM brief, plan item A8).

Rerun: start `cluaiz serve` with a fresh `CLUAIZ_HOME` and `CLUAIZ_PORT=8011`, then
`python -I scripts/copy_live.py <home>`.
