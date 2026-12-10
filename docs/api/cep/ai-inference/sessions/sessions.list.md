---
method: "sessions.list"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Stored sessions (their headers), most recently updated first"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most sessions (default 500, at most 5000)"
    example: null
  - name: "org_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this organisation"
    example: null
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "Only the sessions of this project"
    example: "office-report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.list",
    "params": {
      "project_id": "office-report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "sessions": [
        {
          "created": "2026-12-03T10:00:00.000Z",
          "id": "c1",
          "last_seq": 12,
          "project_id": "office-report",
          "title": "Quarterly report",
          "updated": "2026-12-03T10:05:00.000Z"
        }
      ]
    }
  }
errors: []
---

# sessions.list

Lists stored sessions by their headers, newest change first, across every store the storage rules name (`storage.*`). A session logged before headers existed is listed with the times of its first and last event. `project_id` keeps one project's sessions.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `sessions.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read every session header (within `project_id` when sent)
2. Keep the sessions the caller may open, without memory sessions, within `org_id` when sent
3. Return at most `limit` (default 500, at most 5000), most recently updated first, with the total

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read every session header (within project_id when sent)"]
    P0 --> P1["Keep the sessions the caller may open, without memory sessions, …"]
    P1 --> P2["Return at most limit (default 500, at most 5000), most recently …"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `limit` | integer \| null | No | Most sessions (default 500, at most 5000) |
| `org_id` | string \| null | No | Only the sessions of this organisation |
| `project_id` | string \| null | No | Only the sessions of this project |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.list",
  "params": {
    "project_id": "office-report"
  }
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids, counts and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "sessions": [
      {
        "created": "2026-12-03T10:00:00.000Z",
        "id": "c1",
        "last_seq": 12,
        "project_id": "office-report",
        "title": "Quarterly report",
        "updated": "2026-12-03T10:05:00.000Z"
      }
    ]
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |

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
  "method": "sessions.list",
  "params": {
    "project_id": "office-report"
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
  "method": "sessions.list",
  "params": {
    "project_id": "office-report"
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

Read only. `total` counts every match, `sessions` only the first `limit`.

- [`sessions.create`](sessions.create.md)
- [`sessions.delete`](sessions.delete.md)
- [`sessions.events`](sessions.events.md)
- [`sessions.export`](sessions.export.md)
- [`sessions.get_blob`](sessions.get_blob.md)
- [`sessions.grants`](sessions.grants.md)
- [`sessions.header`](sessions.header.md)
- [`sessions.import`](sessions.import.md)
- [`sessions.index`](sessions.index.md)
- [`sessions.item`](sessions.item.md)
- [`sessions.messages`](sessions.messages.md)
- [`sessions.page`](sessions.page.md)
- [`sessions.put_blob`](sessions.put_blob.md)
- [`sessions.put_messages`](sessions.put_messages.md)
- [`sessions.revoke_grants`](sessions.revoke_grants.md)
- [`sessions.search`](sessions.search.md)
- [`sessions.set_header`](sessions.set_header.md)

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
