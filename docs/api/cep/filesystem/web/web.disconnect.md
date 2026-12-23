---
method: "web.disconnect"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "web"
summary: "Remove a project's saved API key"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "name"
    type: "string"
    req: true
    desc: "The key's name, e.g. `shop`"
    example: "shop"
  - name: "path"
    type: "string | null"
    req: false
    desc: "The project folder (default: the workspace)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "web.disconnect",
    "params": {
      "name": "shop"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "connection": "connection:p-1:shop"
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "A wrong name"
  - code: -32010
    type: "project_unavailable"
    when: "The folder is no registered project of the active organisation"
  - code: -32010
    type: "settings_unavailable"
    when: "The file of the saved keys is damaged or cannot be written; nothing was changed"
---

# web.disconnect

Remove a project's saved API key. Saved APIs that name it can no longer be called with it.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `web.disconnect` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `write` |
| Side effects | Removes the key from `config/tool_settings.json` of the Cluaiz home; owner only |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Check the caller is the owner
2. Resolve `path` to a registered project of the active organisation
3. Remove the key of that name

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Check the caller is the owner"]
    P0 --> P1["Resolve `path` to a registered project of the active organisation"]
    P1 --> P2["Remove the key of that name"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | The short name, e.g. `shop`. |
| `path` | string | No | The project folder, default the workspace. |

Unknown parameters are rejected.

## Request examples

### 1. Remove a key

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.disconnect",
  "params": {
    "name": "shop"
  }
}
```

## Response and field meanings

`connection`: the name that was removed. A name that was not saved gives the same answer.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / `invalid_params` | A name with other characters than letters, digits, `-` and `_` | Correct it |
| `-32002` / `forbidden` | The caller is no member of the project, lacks the scope, or the folder is outside its roots | Inspect `error.data.needs`; use an authorized caller |
| `-32010` / `project_unavailable` | The folder is no registered project of the active organisation, or the user is not its owner or admin | Open or create the project first (`projects.create`, `projects.link`) |
| `-32010` / `settings_unavailable` | `config/tool_settings.json`, which holds the saved keys, is damaged or cannot be written; nothing was changed | Repair the file, or move it away to start a new one |

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This sends the first request above.

```python
import json
import os
import requests

payload = {"jsonrpc": "2.0", "id": 1, "method": "web.disconnect", "params": {"name": "shop"}}
response = requests.post(
    "http://127.0.0.1:8000/v1/cep",
    headers={"Authorization": "Bearer " + os.environ["CLUAIZ_TOKEN"]},
    json=payload, timeout=90,
)
response.raise_for_status()
reply = response.json()
if "error" in reply:
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = {"jsonrpc": "2.0", "id": 1, "method": "web.disconnect", "params": {"name": "shop"}};
const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify(payload),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
const reply = JSON.parse(raw);
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

The key stays valid at the service: revoke it there when it leaked.

- [`web.connections`](web.connections.md)
- [`web.connect`](web.connect.md)

## Implementation reference

- [api/src/cep/methods/web.rs](../../../../../api/src/cep/methods/web.rs)
- [agents/src/plugins/connection.rs](../../../../../agents/src/plugins/connection.rs)
