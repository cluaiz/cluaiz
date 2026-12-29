---
method: "projects.create"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Creates a project with its own folder in the workspace"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields (icon, cover, theme, favorite, groups)"
    example: null
  - name: "name"
    type: "string"
    req: true
    desc: "The project's name; its folder is named after it in kebab case"
    example: "Office report"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.create",
    "params": {
      "name": "Office report"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "id": "office-report-a1b2c3",
      "kind": "dedicated",
      "name": "Office report",
      "revision": 1
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The name is empty or too long"
---

# projects.create

Creates a project with its own folder in the workspace, named after the project in kebab case (`Office Report` → `office-report`, `office-report-2` when that name is taken).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.create` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the projects folder is inside the caller's roots
2. Make a project with its own folder in the workspace and an id from the name
3. Save who made it (`owner`) and the organisation that user has open (`org_id`)
4. Return it with revision 1

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the projects folder is inside the caller's roots"]
    P0 --> P1["Make a project with its own folder in the workspace and an id from …"]
    P1 --> P2["Save who made it (owner) and the organisation that user has open (org_id)"]
    P2 --> P3["Return it with revision 1"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `app` | any | No | The app's own fields (icon, cover, theme, favorite, groups) |
| `name` | string | Yes | The project's name; its folder is named after it in kebab case |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "projects.create",
  "params": {
    "name": "Office report"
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
    "id": "office-report-a1b2c3",
    "kind": "dedicated",
    "name": "Office report",
    "revision": 1
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | The name is empty or too long | Fix the value named in the message; the same request fails again |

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
  "method": "projects.create",
  "params": {
    "name": "Office report"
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
  "method": "projects.create",
  "params": {
    "name": "Office report"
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

A dedicated project keeps its files in its own folder; use `projects.link` for a folder that exists.

- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.link`](projects.link.md)
- [`projects.list`](projects.list.md)
- [`projects.open`](projects.open.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.unlink`](projects.unlink.md)
- [`projects.update`](projects.update.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
