---
method: "projects.link"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "projects"
summary: "A folder as a project: the project that already has it, else a new linked project"
scope: "write"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "app"
    type: "any"
    req: false
    desc: "The app's own fields (icon, cover, theme, favorite, groups), for a new project"
    example: null
  - name: "name"
    type: "string | null"
    req: false
    desc: "Name (default: the folder's name)"
    example: null
  - name: "path"
    type: "string"
    req: true
    desc: "An absolute folder path; the project that already has it is returned"
    example: "C:/Users/me/Downloads"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "projects.link",
    "params": {
      "path": "C:/Users/me/Downloads"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "created": true,
      "project": {
        "id": "downloads-a1b2c3",
        "kind": "linked",
        "path": "C:/Users/me/Downloads"
      }
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "Not an absolute path to a folder, or this folder cannot be used"
  - code: -32002
    type: "forbidden"
    when: "The folder is outside the caller's roots (`data.needs: \"roots\"`)"
---

# projects.link

Makes a folder a project. When a project already has that folder (in any spelling of the path), that project is returned with `created: false`, so the IDE and Work share one project per folder. When that project is not open to the caller, the answer is only that the folder cannot be used. A folder elsewhere becomes a linked project: its own folder in the workspace is named after its id and holds only its agent files and the link; the files stay where they are. A folder directly in the workspace becomes a dedicated project in place.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `projects.link` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Offered to MCP clients |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse a path that is not absolute
2. Check that the folder is inside the caller's roots
3. Return the project that already has this folder when the caller may open it (else refuse), or make a linked project for it
4. Return whether a project was created

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse a path that is not absolute"]
    P0 --> P1["Check that the folder is inside the caller's roots"]
    P1 --> P2["Return the project that already has this folder, or make a linked …"]
    P2 --> P3["Return whether a project was created"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `app` | any | No | The app's own fields (icon, cover, theme, favorite, groups), for a new project |
| `name` | string \| null | No | Name (default: the folder's name) |
| `path` | string | Yes | An absolute folder path; the project that already has it is returned |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "projects.link",
  "params": {
    "path": "C:/Users/me/Downloads"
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
    "created": true,
    "project": {
      "id": "downloads-a1b2c3",
      "kind": "linked",
      "path": "C:/Users/me/Downloads"
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32602` / `invalid_params` | Not an absolute path to a folder | Fix the value named in the message; the same request fails again |
| `-32002` / `forbidden` | The folder is outside the caller's roots (`data.needs: "roots"`) | Call with a caller that has the needed rights |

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
  "method": "projects.link",
  "params": {
    "path": "C:/Users/me/Downloads"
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
  "method": "projects.link",
  "params": {
    "path": "C:/Users/me/Downloads"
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

Idempotent: the same folder returns the same project. No file in the folder is changed.

- [`projects.create`](projects.create.md)
- [`projects.get`](projects.get.md)
- [`projects.groups`](projects.groups.md)
- [`projects.list`](projects.list.md)
- [`projects.open`](projects.open.md)
- [`projects.set_groups`](projects.set_groups.md)
- [`projects.unlink`](projects.unlink.md)
- [`projects.update`](projects.update.md)

## Implementation reference

- [api/src/cep/methods/projects.rs](../../../../../api/src/cep/methods/projects.rs)
