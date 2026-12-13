---
method: "storage.copy"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "storage"
summary: "Copies sessions, and on a whole-store copy also notes, agents, projects, users and the other records, from one store to another and checks each copy, as a task (pull from a replica on a new machine)"
scope: "write"
execution: "task"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "from"
    type: "string"
    req: true
    desc: "Store to copy from"
    example: "team-pg"
  - name: "session_ids"
    type: "array | null"
    req: false
    desc: "Only these sessions (all sessions of `from` when left out)"
    example: null
  - name: "to"
    type: "string"
    req: true
    desc: "Store to copy to"
    example: "files"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "storage.copy",
    "params": {
      "from": "team-pg",
      "to": "files"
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
  - code: -32010
    type: "session_store_unavailable"
    when: "A store could not be reached"
---

# storage.copy

Copies chats from one store to another, as a task, and checks each copy (same event count and last seq in both). Used on a new machine to pull chats from a replica into the primary. Sending the same chats twice adds nothing.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `storage.copy` |
| Execution | Task: the call returns a task id at once; read the result with `tasks.get` |
| Required scope | `write`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Start a task and return its id
2. Open both stores and list the sessions to copy (all, or `session_ids`)
3. Copy each session and check the copy: the same event count and last seq in both
4. Without `session_ids`, copy the records too (notes, agents, projects, users, organisations, activity and the rest); a full copy includes project facts, automation definitions and automation state in both directions. Check that records.not_copied is empty. Stop other writers first
5. Finish the task with the number of sessions, how many were checked, the events added, the failed sessions with their error, and `records`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Start a task and return its id"]
    P0 --> P1["Open both stores and list the sessions to copy (all, or session_ids)"]
    P1 --> P2["Copy each session and check the copy: the same event count and …"]
    P2 --> P3["Without session_ids, copy the records too"]
    P3 --> P4["Finish the task with the sessions, events, failures and records"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `from` | string | Yes | Store to copy from |
| `session_ids` | array \| null | No | Only these sessions (all sessions of `from` when left out) |
| `to` | string | Yes | Store to copy to |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "storage.copy",
  "params": {
    "from": "team-pg",
    "to": "files"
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
| `-32010` / `session_store_unavailable` | A store could not be reached | Check that the store or model is reachable, then retry |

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
  "method": "storage.copy",
  "params": {
    "from": "team-pg",
    "to": "files"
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
  "method": "storage.copy",
  "params": {
    "from": "team-pg",
    "to": "files"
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

Owner only. Runs as a task (`tasks.get`). Copying the same sessions again adds nothing.

- [`storage.clean`](storage.clean.md)
- [`storage.session_config`](storage.session_config.md)
- [`storage.set_rule`](storage.set_rule.md)
- [`storage.set_store`](storage.set_store.md)
- [`storage.status`](storage.status.md)
- [`storage.switch_primary`](storage.switch_primary.md)
- [`storage.sync_now`](storage.sync_now.md)
- [`storage.sync_status`](storage.sync_status.md)
- [`storage.test_store`](storage.test_store.md)
- [`storage.unset_store`](storage.unset_store.md)

## Implementation reference

- [api/src/cep/methods/storage_rules.rs](../../../../../api/src/cep/methods/storage_rules.rs)
