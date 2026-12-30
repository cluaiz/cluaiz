---
method: "storage.usage"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Disk space and Engine storage use by kind; counts in the background and never waits"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params:
  - name: "kind"
    type: "\"models\" | \"downloads\" | \"engine\" | \"backups\" | \"chats\" | \"artifacts\" | \"projects\" | \"media\" | \"tools\" | \"other\" | null"
    req: false
    desc: "Storage kind to include the 20 largest items for"
    example: "models"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.usage",
    "params": {
      "kind": "models"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "counted_at": "2026-12-29T10:00:00Z",
      "counting": false,
      "disk": {
        "free_bytes": 120000000000,
        "name": "C:",
        "total_bytes": 512000000000
      },
      "kinds": [
        {
          "bytes": 1000,
          "count": 1,
          "kind": "models"
        }
      ],
      "largest": [
        {
          "bytes": 1000,
          "id": "m1",
          "name": "Model 1"
        }
      ],
      "used_bytes": 1000
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`kind` is not one of the ten storage kinds"
  - code: -32002
    type: "forbidden"
    when: "Only the Engine's own user may call this (`data.needs: \"owner\"`)"
---

# storage.usage

Returns the disk space of the drive that holds the Engine's home folder, plus how many bytes each of the ten storage kinds uses. The count runs in the background so a call never waits for a disk walk.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `storage.usage` |
| Execution | Synchronous cached snapshot; starts at most one background scan when needed |
| Required scope | `read` (`owner_only: true`) |
| MCP facade | Not exposed |
| Side effects | Read-only; never changes or removes files |

Send the owner's Bearer token when API authentication is enabled. A caller that is not the Engine's own user receives `-32002` (`forbidden`, `data.needs: "owner"`). See [the common CEP contract](../../README.md).

## How it works

1. Look at the last count that the Engine keeps in memory
2. Start one background count when there is none or it is stale, and only when none runs
3. Return the last count at once, with the space of the drive as it was then
4. Add `largest` when `kind` was sent

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, owner check and typed params"]
    A --> K["Last count in memory"]
    K --> S{"Missing or stale, and none running?"}
    S -->|"yes"| B["Start one background count"]
    S -->|"no"| R["JSON-RPC result or error"]
    B --> R
```

## Storage kinds

Every file inside the Engine's home folder counts in exactly one kind, and the sum of all kinds equals `used_bytes`:

- `models`: installed models listed in the registry. The `id` in `largest` is what `models.delete` takes.
- `downloads`: leftover folders and `.part` files from stopped downloads. When `.download.json` is present, `id` is the original download id that `models.discard` takes; otherwise it falls back to `<category>/<folder>`.
- `engine`: Engine binaries in the `bin` folder (`count` is `null`).
- `backups`: backup archives inside `ops.backup_dir` (or `<home>/backups`).
- `chats`: saved chat session folders in `memory/sessions`.
- `artifacts`: saved artifact folders inside workspaces and user folders.
- `projects`: workspace project folders, excluding linked external paths.
- `media`: temporary cached media in `temp_media`.
- `tools`: installed skills, plugins, and MCP servers in `tools`.
- `other`: logs, settings, and anything else inside the Engine's home (`count` is `null`).

Symbolic links and Windows junctions are never followed. Files that vanish or cannot be read during a scan are skipped without aborting the count.

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning |
|---|---|---|---|
| `kind` | one of the 10 kinds above | No | When sent, includes `largest`: up to 20 largest items for that kind, largest first. Omitted when absent. |

## Request examples

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.usage",
  "params": {
    "kind": "models"
  }
}
```

Without `kind` the answer has the totals only:

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.usage",
  "params": {}
}
```

## Response and field meanings

The example shows the shape; sizes, ids and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "counted_at": "2026-12-29T10:00:00Z",
    "counting": false,
    "disk": {
      "free_bytes": 120000000000,
      "name": "C:",
      "total_bytes": 512000000000
    },
    "kinds": [
      {
        "bytes": 1000,
        "count": 1,
        "kind": "models"
      }
    ],
    "largest": [
      {
        "bytes": 1000,
        "id": "m1",
        "name": "Model 1"
      }
    ],
    "used_bytes": 1000
  }
}
```

| Field | Meaning |
|---|---|
| `disk` | Name, free and total bytes of the drive that holds the Engine's home folder; `null` before the first count ended |
| `used_bytes` | All bytes inside the home folder, the sum of all kinds |
| `kinds` | Bytes and number of items of each kind; `count` is `null` where items are not counted |
| `largest` | Up to 20 largest items of the asked `kind`, largest first; only with `kind` |
| `counting` | `true` while a count runs in the background |
| `counted_at` | When the shown count ended; `null` before the first one ended |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | `kind` is not one of the ten storage kinds, or a field is unknown | Use a kind from the list above |
| `-32002` / `forbidden` | The caller is not the Engine's own user (`data.needs: "owner"`) | Call with the owner token |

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
  "method": "storage.usage",
  "params": {
    "kind": "models"
  }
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
  "method": "storage.usage",
  "params": {
    "kind": "models"
  }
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

While the first scan is running, `counting` is `true`, `counted_at` is `null`, `used_bytes` is `0`, and `kinds` is `[]`. A second call during a running scan never starts another scan. After a model is downloaded, deleted, or discarded, after `storage.clean`, or after `system.backup`, the cache is marked stale so the next call refreshes in the background.

- [`storage.status`](storage.status.md): temporary media count only.
- [`storage.clean`](storage.clean.md): clears temporary media.
- [`models.delete`](../../models/models/models.delete.md): removes an installed model (`bin` or `permanent`).
- [`models.discard`](../../models/models/models.discard.md): removes a stopped download permanently.

## Implementation reference

- [api/src/cep/methods/storage.rs](../../../../../api/src/cep/methods/storage.rs)
- [api/src/cep/methods/storage_usage.rs](../../../../../api/src/cep/methods/storage_usage.rs)
- [api/src/cep/methods/storage_cache.rs](../../../../../api/src/cep/methods/storage_cache.rs)
