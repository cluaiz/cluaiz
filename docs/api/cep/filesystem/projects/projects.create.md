---
method: "projects.create"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Creates a project with its own folder: in the workspace, or in the organisation the caller works in"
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
    desc: "The project's name; its folder is named after its id"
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
      "id": "prj_9d41f0a7c3be2586",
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

Creates a project with a folder of its own. Working in an organisation it is made there, in `<CLUAIZ_HOME>/organisations/<org id>/projects/`; in Personal in `<CLUAIZ_HOME>/workspace/`. The folder is named after the project's random id, and its record is `.agents/project.json` in it, so the project can get a new name without anything being moved.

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

1. Refuse an empty or too long name
2. Make a random id and the folder with that name, in the place the caller works in
3. Save `.agents/project.json`
4. Return the project

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse an empty or too long name"]
    P0 --> P1["Make a random id and the folder with that name, in the place …"]
    P1 --> P2["Save .agents/project.json"]
    P2 --> P3["Return the project"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `app` | any | No | The app's own fields (icon, cover, theme, favorite, groups) |
| `name` | string | Yes | The project's name; its folder is named after its id |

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
    "id": "prj_9d41f0a7c3be2586",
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
