---
method: "web.connections"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "web"
summary: "The names of a project's saved API keys, never the keys"
scope: "read"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: true
params:
  - name: "path"
    type: "string | null"
    req: false
    desc: "The project folder (default: the workspace)"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "web.connections",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "connections": [
        "connection:p-1:shop"
      ],
      "project_id": "p-1"
    }
  }
errors:
  - code: -32010
    type: "project_unavailable"
    when: "The folder is no registered project of the active organisation"
---

# web.connections

List the names of the API keys saved for a project. The keys themselves are returned by no method.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `web.connections` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `read` |
| Side effects | Read only; owner only |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Check the caller is the owner
2. Resolve `path` to a registered project of the active organisation
3. Return the names of its saved keys

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Check the caller is the owner"]
    P0 --> P1["Resolve `path` to a registered project of the active organisation"]
    P1 --> P2["Return the names of its saved keys"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `path` | string | No | The project folder, default the workspace. |

Unknown parameters are rejected.

## Request examples

### 1. The keys of the open project

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.connections",
  "params": {}
}
```

## Response and field meanings

`project_id`, and `connections`: each name as `web.request` takes it, `connection:<project id>:<name>`.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32002` / `forbidden` | The caller is no member of the project, lacks the scope, or the folder is outside its roots | Inspect `error.data.needs`; use an authorized caller |
| `-32010` / `project_unavailable` | The folder is no registered project of the active organisation, or the user is not its owner or admin | Open or create the project first (`projects.create`, `projects.link`) |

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

payload = {"jsonrpc": "2.0", "id": 1, "method": "web.connections", "params": {}}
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
const payload = {"jsonrpc": "2.0", "id": 1, "method": "web.connections", "params": {}};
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

Keys saved through the `http-request` plugin's settings are the same ones and are listed too.

- [`web.connect`](web.connect.md)
- [`web.disconnect`](web.disconnect.md)
- [`web.request`](web.request.md)

## Implementation reference

- [api/src/cep/methods/web.rs](../../../../../api/src/cep/methods/web.rs)
- [agents/src/plugins/connection.rs](../../../../../agents/src/plugins/connection.rs)
