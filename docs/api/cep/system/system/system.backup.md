---
method: "system.backup"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "system"
summary: "One zip of the home's memory (sessions with their vectors, notes, users, organisations, activity), config, and the work in workspace and organisations (projects, artifacts, agent files), with a backup.json manifest, in `ops.backup_dir`. Sessions kept in a database or object store are backed up with that store's own tools; the manifest names them. Restore with `cluaiz restore <file>` while the server is stopped"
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

Writes one zip of the home's `memory/` (sessions with their vectors, notes, users, organisations, activity), `config/` (settings, storage rules, keys), `workspace/` (projects, artifacts and agent files of Personal) `organisations/` (the same of each organisation) and `CLUAIZ.md` (the rules for every project) into `ops.backup_dir` (default `<CLUAIZ_HOME>/backups`), with a `backup.json` manifest: format, time, Engine version, file count and the stores of `config/storage.json` other than the built-in files. The zip holds the keys of `permission.json` and the store URLs of `storage.json`: keep it as safely as the home.

## How it works

1. Every file under `memory/`, `config/`, `workspace/` and `organisations/` goes in, and `CLUAIZ.md`; each session's saved KV cache (`kv/`) only with `with_kv: true` (large; the model makes it again). In a project, `node_modules`, `target`, `.venv` and `__pycache__` stay out (its tools make them again), and so does a folder that only a link leads to. A project whose folder lies outside the home is not in the zip. Models are never in it.
2. Logs are append-only and a line cut while it was written is skipped on read, so a backup taken while the Engine runs holds every whole line up to that moment.
3. Sessions kept in a database or an object store are not in the zip: back those up with the store's own tools (`pg_dump`, `mongodump`, bucket versioning); the manifest and `external_stores` name them.

## Restore

`cluaiz restore <file>` with the server of that home stopped (it refuses while `/health` answers). What the home held of each part in the zip moves to `<part>.before-restore-<time>` first; nothing is deleted. A zip of Engine 0.4.0 or older holds only `memory/` and `config/`, and `workspace/` and `organisations/` stay as they are.

## Errors and recovery

| Code / type | Meaning | Recovery |
|---|---|---|
| `-32002` | Not the owner | Call as the owner |
| `-32010` / `backup_failed` | The zip could not be written (the message says why: disk full, folder not writable) | Free space or set `ops.backup_dir`, then call again |

## Implementation reference

- [api/src/cep/methods/system.rs](../../../../../api/src/cep/methods/system.rs)
- [agents/src/memory/backup.rs](../../../../../agents/src/memory/backup.rs)
- [cmd/src/cli/restore.rs](../../../../../cmd/src/cli/restore.rs)

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `system.backup` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Pick the folder: settings `ops.backup_dir`, else `backups` in the home
2. Write one zip of the home's memory (sessions with their vectors, notes, users, organisations, activity), config, and the work in workspace and organisations, with a `backup.json` manifest
3. Return its path, file count, size and the external stores it did not include

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Pick the folder: settings ops.backup_dir, else backups in the home"]
    P0 --> P1["Write one zip of the home's memory (sessions with their vectors, …"]
    P1 --> P2["Return its path, file count, size and the external stores it did …"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `with_kv` | boolean | No | Keep each session's saved KV cache too (large; the model makes it again; default false) |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "system.backup",
  "params": {}
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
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
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32010` / `backup_failed` | The backup could not be written (the message says why) | Check that the store or model is reachable, then retry |

Match on `error.code` and `error.data.type`, not on the message text.

## cURL

Save the request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

```python
import json, os, requests

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "system.backup",
  "params": {}
}''')
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=60,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"]))
print(reply["result"])
```

## JavaScript / Node.js

Keep the token in a trusted client, never in a public web page.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "system.backup",
  "params": {}
};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const reply = await response.json();
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

Owner only, not offered through MCP. Sessions kept in a database or object store are backed up with that store's own tools. Restore with `cluaiz restore <file>` while the server is stopped.

- [`system.audit`](system.audit.md)
- [`system.events`](system.events.md)
- [`system.exec`](system.exec.md)
- [`system.info`](system.info.md)
- [`system.live`](system.live.md)
- [`system.plan`](system.plan.md)
- [`system.ps`](system.ps.md)
- [`system.update_check`](system.update_check.md)

## Implementation reference

- [api/src/cep/methods/system.rs](../../../../../api/src/cep/methods/system.rs)
