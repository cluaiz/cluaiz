---
method: "projects.list"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "The caller's projects and those opened to them, newest change first. One that is locked now has no name or folder but `locked` and `locked_by` (`lock.open`). `homes`: the folders with agent files of their organisations, of the teams they are in and their own there; each is named like a project by its id, and `role` says what the caller may do in it"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.list",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "projects": [
        {
          "folder": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586",
          "id": "prj_9d41f0a7c3be2586",
          "kind": "dedicated",
          "name": "Office report",
          "revision": 1,
          "work_dir": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586"
        }
      ]
    }
  }
errors: []
---

# projects.list

Lists the caller's projects: those in `<CLUAIZ_HOME>/workspace/` and those of their organisations in `organisations/<org id>/projects/`, which are the folders with `.agents/project.json`. Nothing else stores the list. `folder` holds the project's agent files (`.agents/`); `work_dir` is where its files are: the folder itself, or the folder a linked project points at. `teams` are the teams that work on it. `homes` are the folders with agent files that are no projects: of each organisation of the caller, of the teams they are in and their own one there. A home is named in `path` or `project_id` of other methods like a project, and `role` says what the caller may do in it.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.list` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read every project, and the folders of the caller's organisations
2. Keep those the caller may open
3. Return them, newest change first, with the projects root

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read every project, and the folders of the caller's organisat …"]
    P0 --> P1["Keep those the caller may open"]
    P1 --> P2["Return them, newest change first, with the projects root"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method has no parameters; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "projects.list",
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
    "projects": [
      {
        "folder": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586",
        "id": "prj_9d41f0a7c3be2586",
        "kind": "dedicated",
        "name": "Office report",
        "revision": 1,
        "work_dir": "C:/Users/me/.cluaiz/workspace/prj_9d41f0a7c3be2586"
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
  "method": "projects.list",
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
  "method": "projects.list",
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

Read only.

- [`projects.create`](projects.create.md)
- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.link`](projects.link.md)
- [`projects.open`](projects.open.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.unlink`](projects.unlink.md)
- [`projects.update`](projects.update.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
