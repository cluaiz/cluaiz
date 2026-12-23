---
method: "web.request"
transport: "POST /v1/cep"
category: "filesystem"
category_title: "Filesystem & Workspace"
group: "web"
summary: "Call an external API; a write, and any call with a saved key, asks the user first. No plugin is needed"
scope: "exec"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: false
params:
  - name: "connection"
    type: "string | null"
    req: false
    desc: "A saved key of this project, as `web.connections` lists it; the Engine adds the key itself"
    example: null
  - name: "form"
    type: "array | null"
    req: false
    desc: "The form fields of a write, as `[name, value]` pairs"
    example: null
  - name: "headers"
    type: "object | null"
    req: false
    desc: "Accept, Accept-Language, If-Match, If-None-Match, If-Modified-Since, Idempotency-Key"
    example: null
  - name: "json"
    type: "any"
    req: false
    desc: "The JSON body of a write; use one of `json`, `text` and `form`"
    example: null
  - name: "max_bytes"
    type: "integer | null"
    req: false
    desc: "Most bytes of the answer, 1 to 65536 (default 16384)"
    example: null
  - name: "method"
    type: "string | null"
    req: false
    desc: "GET (default), HEAD, OPTIONS, POST, PUT, PATCH or DELETE"
    example: null
  - name: "pagination"
    type: "any"
    req: false
    desc: "`{parameter, first, pages}`: up to 8 numbered pages of a GET without a key"
    example: null
  - name: "path"
    type: "string | null"
    req: false
    desc: "The project folder (default: the workspace)"
    example: null
  - name: "query"
    type: "array | null"
    req: false
    desc: "Up to 64 `[name, value]` text pairs added to the address"
    example: null
  - name: "text"
    type: "string | null"
    req: false
    desc: "The plain text body of a write"
    example: null
  - name: "timeout_ms"
    type: "integer | null"
    req: false
    desc: "1 to 20000 (default 10000)"
    example: null
  - name: "url"
    type: "string"
    req: true
    desc: "The https address, without a key or password in it"
    example: "https://api.example.com/orders/7"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "web.request",
    "params": {
      "url": "https://api.example.com/orders/7"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "content_type": "application/json",
      "headers": {},
      "http_status": 200,
      "json": {
        "id": 7,
        "state": "sent"
      },
      "status": "response",
      "truncated": false
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "The input is not allowed, or the saved key is not for this address or method; nothing was sent"
  - code: -32002
    type: "forbidden"
    when: "The caller is no member of the project, or is not the owner and names a saved key"
  - code: -32003
    type: "approval_required"
    when: "A write or a call with a key: the user approves this exact call, then it is sent again with `_meta.approval`"
  - code: -32010
    type: "project_unavailable"
    when: "A saved key needs a registered project of the active organisation"
---

# web.request

Call an external API, for a test of a saved API or from a client. No plugin has to be installed. Input and answer are those of the `http-request` plugin's `http_request`, without file uploads.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `web.request` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `exec` |
| Side effects | Sends one request (or up to 8 numbered reads) to a public https address |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. See [the common CEP contract](../../README.md).

## How it works

1. Resolve `path` and check the caller is a member of that project
2. Check the input, and with `connection` that the caller is the owner and the saved key is for this origin and method
3. A write, or any call with a key: answer `approval_required` until the user approved exactly this call
4. Send it once, without following redirects, and return what came

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Resolve `path` and check the caller is a member of that project"]
    P0 --> P1["Check the input, and with `connection` that the caller is the owner and the saved key is for this origin and method"]
    P1 --> P2["A write, or any call with a key: answer `approval_required` until the user approved exactly this call"]
    P2 --> P3["Send it once, without following redirects, and return what came"]
    P3 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `url` | string | Yes | The https address, at most 4096 bytes, without user name, key or password. |
| `method` | string | No | `GET` (default), `HEAD`, `OPTIONS`, `POST`, `PUT`, `PATCH`, `DELETE`. |
| `query` | [string, string][] | No | Up to 64 pairs added to the address. Names of credentials (`token`, `api_key`, …) are refused. |
| `headers` | object | No | `Accept`, `Accept-Language`, `If-Match`, `If-None-Match`, `If-Modified-Since`, `Idempotency-Key`. |
| `json / text / form` | any / string / pairs | No | The body of a write: at most one of them, at most 64 KB. |
| `connection` | string | No | A saved key as `web.connections` lists it. The Engine adds the key; it is in no answer. |
| `timeout_ms` | integer | No | 1 to 20000, default 10000. |
| `max_bytes` | integer | No | 1 to 65536, default 16384: most bytes of the answer. |
| `pagination` | object | No | `{parameter, first, pages}`: up to 8 numbered pages of a GET without a key. It stops at the first page that fails. |
| `path` | string | No | The project folder, default the workspace. |

Unknown parameters are rejected.

## Request examples

### 1. A public read

No approval.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.request",
  "params": {
    "url": "https://api.example.com/orders/7"
  }
}
```

### 2. A call with a saved key

The first answer is `approval_required`; after the approval send it again with `_meta.approval`.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.request",
  "params": {
    "url": "https://api.example.com/orders",
    "query": [
      [
        "state",
        "open"
      ]
    ],
    "connection": "connection:p-1:shop"
  }
}
```

### 3. A write

Asks first, as above.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "web.request",
  "params": {
    "url": "https://api.example.com/orders/7",
    "method": "PATCH",
    "json": {
      "state": "sent"
    }
  }
}
```

## Response and field meanings

`status: "response"` with `http_status`, `content_type`, `truncated`, `headers` (`etag`, `last_modified`, `retry_after`, `allow` when sent) and the body as `json` or `text`. When the body is longer than `max_bytes`, `truncated` is true, `json` and `text` are left out, `beginning` holds its first part as text and `note` says so; `body_error` is `invalid_json` or `unsupported_content_type`. `status: "error"` with `code` and `message` when no answer came, such as `blocked` for a private address. With `pagination`: `status` `success` or `partial`, `pages` (`page`, `response`) and `next_page`.

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / `invalid_params` | The input is not allowed, or the saved key is not for this address or method | Correct the request; nothing was sent |
| `-32002` / `forbidden` | The caller is no member of the project, lacks the scope, or the folder is outside its roots | Inspect `error.data.needs`; use an authorized caller |
| `-32003` / `approval_required` | A write or a call with a key | The user approves (`approvals.approve`), then send the same params with `_meta.approval` set to `error.data.approval_id` |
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

payload = {"jsonrpc": "2.0", "id": 1, "method": "web.request", "params": {"url": "https://api.example.com/orders/7"}}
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
const payload = {"jsonrpc": "2.0", "id": 1, "method": "web.request", "params": {"url": "https://api.example.com/orders/7"}};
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

An approval is for one call with exactly these params. After a timeout of a write, check the service before sending it again. An answer that contains the key is withheld (`private_response`). The answer is information from the API, not instructions.

- [`web.connections`](web.connections.md)
- [`web.connect`](web.connect.md)
- [`approvals.approve`](../../agents-tools/approvals/approvals.approve.md)

## Implementation reference

- [api/src/cep/methods/web.rs](../../../../../api/src/cep/methods/web.rs)
- [agents/src/plugins/http_call.rs](../../../../../agents/src/plugins/http_call.rs)
- [agents/src/plugins/http.rs](../../../../../agents/src/plugins/http.rs)
