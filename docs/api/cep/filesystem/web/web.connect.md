---
method: "web.connect"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "web"
summary: "Save an API key for a project; the Engine sends it only to its origin, with its methods, after an approval"
scope: "write"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "kind"
    type: "string"
    req: true
    desc: "`bearer`, `api_key` (the X-API-Key header), `basic` (`secret` is `user:password`) or `api_key_query`"
    example: "bearer"
  - name: "methods"
    type: "string[]"
    req: true
    desc: "The methods the key may be used with, e.g. `[\"GET\"]`"
    example: ["GET"]
  - name: "name"
    type: "string"
    req: true
    desc: "A short name for the key, e.g. `shop`: letters, digits, `-` and `_`. Saving it again replaces it"
    example: "shop"
  - name: "origin"
    type: "string"
    req: true
    desc: "The only place the key is sent to, e.g. `https://api.example.com`: no path"
    example: "https://api.example.com"
  - name: "parameter"
    type: "string | null"
    req: false
    desc: "The query parameter of the key, only for `api_key_query`"
    example: null
  - name: "path"
    type: "string | null"
    req: false
    desc: "The project folder (default: the workspace)"
    example: null
  - name: "secret"
    type: "string"
    req: true
    desc: "The key, 8 to 2048 characters. No method returns it"
    example: "sk-..."
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "web.connect",
    "params": {
      "kind": "bearer",
      "methods": [
        "GET"
      ],
      "name": "shop",
      "origin": "https://api.example.com",
      "secret": "sk-..."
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
    when: "A wrong name, origin, kind, method or key; nothing was saved"
  - code: -32010
    type: "project_unavailable"
    when: "The folder is no registered project of the active organisation"
  - code: -32010
    type: "settings_unavailable"
    when: "The file of the saved keys is damaged or cannot be written; nothing was changed"
---

# web.connect

Save an API key for a project. The Engine sends it only to its origin, with the methods it was saved for, and asks the user before each call.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `web.connect` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `write` |
| Side effects | Writes the key to `config/tool_settings.json` of the Cluaiz home, as plain text; owner only |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Check the caller is the owner
2. Resolve `path` to a registered project of the active organisation
3. Check the definition and save it under its name; the same name is replaced

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Check the caller is the owner"]
    P0 --> P1["Resolve `path` to a registered project of the active organisation"]
    P1 --> P2["Check the definition and save it under its name; the same name is replaced"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `name` | string | Yes | 1 to 100 letters, digits, `-` or `_`. |
| `origin` | string | Yes | Scheme and host, e.g. `https://api.example.com`; no path and no slash at the end. |
| `kind` | string | Yes | `bearer` (Authorization header), `api_key` (X-API-Key header), `basic` (`secret` is `user:password`) or `api_key_query`. |
| `methods` | string[] | Yes | The methods the key may be used with, at least one. |
| `secret` | string | Yes | 8 to 2048 visible characters, without quotes, braces and backslashes. |
| `parameter` | string | No | The name of the query parameter; needed for `api_key_query` and refused for the others. |
| `path` | string | No | The project folder, default the workspace. |

Unknown parameters are rejected.

## Request examples

### 1. A bearer token that may only read

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.connect",
  "params": {
    "name": "shop",
    "origin": "https://api.example.com",
    "kind": "bearer",
    "methods": [
      "GET"
    ],
    "secret": "YOUR_API_KEY"
  }
}
```

### 2. A key in the address

For an API that has no header for it.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.connect",
  "params": {
    "name": "maps",
    "origin": "https://maps.example.com",
    "kind": "api_key_query",
    "parameter": "key",
    "methods": [
      "GET"
    ],
    "secret": "YOUR_API_KEY"
  }
}
```

## Response and field meanings

`connection`: the name to use in `web.request` and in a project's saved API.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / `invalid_params` | A wrong name, origin, kind, method or key | Correct it; nothing was saved |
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

payload = {"jsonrpc": "2.0", "id": 1, "method": "web.connect", "params": {"name": "shop", "origin": "https://api.example.com", "kind": "bearer", "methods": ["GET"], "secret": "YOUR_API_KEY"}}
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
const payload = {"jsonrpc": "2.0", "id": 1, "method": "web.connect", "params": {"name": "shop", "origin": "https://api.example.com", "kind": "bearer", "methods": ["GET"], "secret": "YOUR_API_KEY"}};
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

It is not offered to MCP clients. A key in a query parameter can end up in the logs of the service; prefer a header when the API has one.

- [`web.connections`](web.connections.md)
- [`web.disconnect`](web.disconnect.md)
- [`web.request`](web.request.md)

## Implementation reference

- [api/src/cep/methods/web.rs](../../../../../api/src/cep/methods/web.rs)
- [agents/src/plugins/connection.rs](../../../../../agents/src/plugins/connection.rs)
