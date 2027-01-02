---
method: "projects.open"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Records that a project was opened (the IDE's recent folders) and returns it"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "id"
    type: "string"
    req: true
    desc: "The project's id"
    example: "prj_27c8b3e6a0f15d94"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.open",
    "params": {
      "id": "prj_27c8b3e6a0f15d94"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "prj_27c8b3e6a0f15d94",
      "opened": "2026-12-03T10:00:00.000Z"
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
---

# projects.open

Records the time a project was opened. Recent folders of the IDE are the projects ordered by `opened`. A project the caller has no role in answers `project_not_found`, like one that is not there.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.open` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Record the time the project was opened
2. Return the project

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Record the time the project was opened"]
    P0 --> P1["Return the project"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `id` | string | Yes | The project's id |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "projects.open",
  "params": {
    "id": "prj_27c8b3e6a0f15d94"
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
    "id": "prj_27c8b3e6a0f15d94",
    "opened": "2026-12-03T10:00:00.000Z"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `project_not_found` | No project with this id | Check the id (list the items first); it may have been removed |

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
  "method": "projects.open",
  "params": {
    "id": "prj_27c8b3e6a0f15d94"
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
  "method": "projects.open",
  "params": {
    "id": "prj_27c8b3e6a0f15d94"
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

Used for the recent list; nothing else changes.

- [`projects.create`](projects.create.md)
- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.link`](projects.link.md)
- [`projects.list`](projects.list.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.unlink`](projects.unlink.md)
- [`projects.update`](projects.update.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
