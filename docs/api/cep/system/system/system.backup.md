---
method: "system.backup"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "system"
summary: "One zip of the home's memory (sessions with their vectors, notes, users, organisations, activity) and config, with a backup.json manifest, in `ops.backup_dir`. Sessions kept in a database or object store are backed up with that store's own tools; the manifest names them. Restore with `cluaiz restore <file>` while the server is stopped"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "with_kv"
    type: "boolean"
    req: false
    desc: "Keep each session's saved KV cache too (large; the model makes it again; default false)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "system.backup",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "bytes": 18234567,
      "external_stores": [
        "pg (sql)"
      ],
      "files": 412,
      "path": "C:/Users/me/.cluaiz/backups/cluaiz-backup-20261205-120000-3f9a1c.zip"
    }
  }
errors:
  - code: -32010
    type: "backup_failed"
    when: "The backup could not be written (the message says why)"
---

# system.backup

Writes one zip of the home's `memory/` (sessions with their vectors, notes, users, organisations, activity) and `config/` (settings, storage rules, keys) into `ops.backup_dir` (default `<CLUAIZ_HOME>/backups`), with a `backup.json` manifest: format, time, Engine version, file count and the stores of `config/storage.json` other than the built-in files. The zip holds the keys of `permission.json` and the store URLs of `storage.json`: keep it as safely as the home.

## How it works

1. Every file under `memory/` and `config/` goes in; each session's saved KV cache (`kv/`) only with `with_kv: true` (large; the model makes it again).
2. Logs are append-only and a line cut while it was written is skipped on read, so a backup taken while the Engine runs holds every whole line up to that moment.
3. Sessions kept in a database or an object store are not in the zip: back those up with the store's own tools (`pg_dump`, `mongodump`, bucket versioning); the manifest and `external_stores` name them.

## Restore

`cluaiz restore <file>` with the server of that home stopped (it refuses while `/health` answers). What the home held of `memory/` and `config/` moves to `<part>.before-restore-<time>` first; nothing is deleted.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32002` | Not the owner | Call as the owner |
| `-32010` / `backup_failed` | The zip could not be written (the message says why: disk full, folder not writable) | Free space or set `ops.backup_dir`, then call again |

## Implementation reference

- [api/src/cep/methods/system.rs](../../../../../api/src/cep/methods/system.rs)
- [agents/src/memory/backup.rs](../../../../../agents/src/memory/backup.rs)
- [cmd/src/cli/restore.rs](../../../../../cmd/src/cli/restore.rs)
