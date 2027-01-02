---
method: "projects.unlink"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "Takes a project out of the list; no file is deleted (its project.json is renamed)"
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
    "method": "projects.unlink",
    "params": {
      "id": "prj_27c8b3e6a0f15d94"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "files_kept": true,
      "id": "prj_27c8b3e6a0f15d94",
      "removed": true
    }
  }
errors:
  - code: -32004
    type: "project_not_found"
    when: "No project with this id"
  - code: -32002
    type: "forbidden"
    when: "The caller is neither its owner nor an admin of its organisation (`data.needs: \"org_admin\"`)"
---

# projects.unlink

Takes a project out of the list without deleting any file: its `project.json` is renamed to `project.removed.json`. The folder and, for a linked project, the linked files stay. Only its owner and the owner and admins of its organisation may do this; a member gets `forbidden`, and for everybody else the project does not exist.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.unlink` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Find the project
2. Rename its project.json so it leaves the list
3. Return `files_kept: true`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Find the project"]
    P0 --> P1["Rename its project.json so it leaves the list"]
    P1 --> P2["Return files_kept: true"]
    P2 --> R["JSON-RPC result or error"]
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
  "method": "projects.unlink",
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
    "files_kept": true,
    "id": "prj_27c8b3e6a0f15d94",
    "removed": true
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32004` / `project_not_found` | No project with this id | Check the id (list the items first); it may have been removed |
| `-32002` / `forbidden` | The caller is neither its owner nor an admin of its organisation (`data.needs: "org_admin"`) | Call as the owner of the project, or as an admin of its organisation |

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
  "method": "projects.unlink",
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
  "method": "projects.unlink",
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

No file is deleted. Linking the folder again (`projects.link`) makes it a project again.

- [`projects.create`](projects.create.md)
- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.link`](projects.link.md)
- [`projects.list`](projects.list.md)
- [`projects.open`](projects.open.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.update`](projects.update.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
