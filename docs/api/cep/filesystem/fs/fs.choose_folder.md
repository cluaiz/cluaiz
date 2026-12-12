---
method: "fs.choose_folder"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "fs"
summary: "Opens the host folder picker and returns the chosen folder; the workspace stays as it is"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "fs.choose_folder",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "path": "C:/Users/me/Downloads"
    }
  }
errors:
  - code: -32002
    type: "forbidden"
    when: "The caller is not the owner (`data.needs: \"owner\"`): it opens a dialog on the host"
---

# fs.choose_folder

Opens the folder dialog on the Engine's machine and returns the folder the user chose, or `null` when the dialog is closed. Unlike `fs.pick_folder`, the Engine's workspace does not change, so an app can pick a folder for a project (`projects.link`) without moving the file tree or the chats of other projects.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `fs.choose_folder` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read`; owner only |
| MCP | Not offered through MCP |
| Idempotent | Yes: the same call again gives the same state |
| Side effects | None: read only |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Open the folder dialog on the Engine's machine
2. When a folder is chosen, check that it is inside the caller's roots
3. Return its path, or `null` when the dialog was closed

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Open the folder dialog on the Engine's machine"]
    P0 --> P1["When a folder is chosen, check that it is inside the caller's roots"]
    P1 --> P2["Return its path, or null when the dialog was closed"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "fs.choose_folder",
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
    "path": "C:/Users/me/Downloads"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`): it opens a dialog on the host | Call with a caller that has the needed rights |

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
  "method": "fs.choose_folder",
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
  "method": "fs.choose_folder",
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

Owner only, because it opens a window on the host. The Engine's workspace does not change (`fs.pick_folder` changes it).

- [`fs.copy`](fs.copy.md)
- [`fs.delete`](fs.delete.md)
- [`fs.list`](fs.list.md)
- [`fs.mkdir`](fs.mkdir.md)
- [`fs.pick_folder`](fs.pick_folder.md)
- [`fs.read`](fs.read.md)
- [`fs.rename`](fs.rename.md)
- [`fs.write`](fs.write.md)

## Implementation reference

- [api/src/cep/methods/fs.rs](../../../../../api/src/cep/methods/fs.rs)
