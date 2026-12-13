---
method: "storage.switch_primary"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Copies sessions and supported records, checks each session history, then makes the destination the default primary, as a task"
scope: "write"
execution: "task"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "to"
    type: "string"
    req: true
    desc: "The store that becomes the default primary"
    example: "local-db"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.switch_primary",
    "params": {
      "to": "local-db"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "task": {
        "status": "working",
        "task_id": "t_5f0c…"
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The store does not exist or keeps blobs only"
  - code: -32005
    type: "copy_incomplete"
    when: "A queue or copy check failed, or records could not copy. The primary did not change"
---

# storage.switch_primary

Makes another store the default primary after flushing the source and destination queues and copying every chat and supported record. The old store keeps its data until the user removes it. Stop other writers while the task runs.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.switch_primary` |
| Execution | Task: the call returns a task id at once; read the result with `tasks.get` |
| Required scope | `write`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the new default primary is a store that keeps sessions
2. Start a task and return its id
3. Flush the source and destination queues. Stop if either flush fails.
4. For a switch to files, resolve local project folders and restore facts, automation definitions and run state. A missing handler or invalid record blocks the switch.
5. Copy sessions, compare their full event histories, and copy the supported records.
6. Save the new default primary.

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the new default primary is a store that keeps sessions"]
    P0 --> P1["Start a task and return its id"]
    P1 --> P2["Flush queues and check where the records can go"]
    P2 --> P3["Copy and verify sessions and supported records, then save the new default primary"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `to` | string | Yes | The store that becomes the default primary |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.switch_primary",
  "params": {
    "to": "local-db"
  }
}
```

## Response and field meanings

The call returns a task at once. Poll `tasks.get` with its `task_id`; the finished task holds the result described under How it works.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "task": {
      "status": "working",
      "task_id": "t_5f0c…"
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32602` / `invalid_params` | The store does not exist or keeps blobs only | Fix the value named in the message; the same request fails again |
| `-32005` / `copy_incomplete` | A queue or copy check failed, or records could not copy. The primary did not change | Read the current state, then decide; do not retry in a loop |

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
  "method": "storage.switch_primary",
  "params": {
    "to": "local-db"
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
  "method": "storage.switch_primary",
  "params": {
    "to": "local-db"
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

Owner only. Runs as a task. When any session fails, the primary stays (`copy_incomplete`). The old store keeps its data until it is removed.

- [`storage.clean`](storage.clean.md)
- [`storage.copy`](storage.copy.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.test_store`](storage.test_store.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
