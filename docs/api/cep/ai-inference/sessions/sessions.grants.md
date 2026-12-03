---
method: "sessions.grants"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "sessions"
summary: "Tools the user allowed for this session, with minutes left"
scope: "read"
execution: "sync"
mcp: true
owner_only: false
destructive: false
idempotent: true
params:
  - name: "session_id"
    type: "string"
    req: true
    desc: "The session: the same value as `session_id` in chat completions"
    example: "c1"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "sessions.grants",
    "params": {
      "session_id": "c1"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "grants": [
        {
          "minutes_left": 42,
          "tool": "web-search"
        }
      ],
      "session_id": "c1"
    }
  }
errors: []
---

# sessions.grants

Inspect the tool approvals remembered for one conversation. This is the session-scoped remembered permission view, not a list of pending owner decisions or installed tools.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; logical method `sessions.grants` |
| Execution | Synchronous domain result in the JSON-RPC result field |
| Required scope | `read` |
| MCP facade | Eligible for the current read-only MCP facade |
| Side effects | Read/control behavior described below; this scope alone is not a promise of zero side effects |

Send a Bearer token when API authentication is enabled. Authentication failures are HTTP 401; ordinary CEP method errors are JSON-RPC error objects, normally with HTTP 200. A successful HTTP status alone does not prove the operation succeeded. See [the common CEP contract](../../README.md).

## How it works

1. Load/replay the selected session’s remembered grants
2. Keep the grants whose lifetime is still active
3. Return tool ids and remaining minutes

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, principal and typed params"]
    A --> P0["Load/replay the selected session’s remembered grants"]
    P0 --> P1["Keep the grants whose lifetime is still active"]
    P1 --> P2["Return tool ids and remaining minutes"]
    P2 --> R["JSON-RPC result or explicit error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `session_id` | string | Yes | The session: the same value as `session_id` in chat completions Use the same session_id that the client sends as session_id to chat completions. A stream id, note id or title is not a session id. |

Unknown top-level method parameters are rejected. `params._meta` is protocol metadata, not a domain option; approval retries must preserve the same method and domain parameters. Where a parameter is optional, omission follows the method-specific rules above rather than implying a universal zero or empty-string default.

## Request examples

Examples describe contracts, not measured execution. Replace IDs, paths and installed-package names with real values from your Engine. Do not execute write/delete/process examples against valuable data merely to read the documentation.

### 1. Basic request

This request uses the documented selection. Read the result semantics below before acting on it.

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "sessions.grants",
  "params": {
    "session_id": "c1"
  }
}
```

### 2. Inspect a selected session

Use the same session id that received the remembered approval.

```json
{
  "jsonrpc": "2.0",
  "id": 2,
  "method": "sessions.grants",
  "params": {
    "session_id": "conversation-with-tools"
  }
}
```

## Response and field meanings

grants[] entries contain tool and minutes_left. Remaining time is not the original requested lifetime. An empty array means no remembered grants remain for this session; it does not mean no tools are installed or attached.

The following response is an illustrative shape. IDs, byte counts, timings and array contents depend on the actual request and machine; shortened nested objects are not a second schema or a measured result.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "session_id": "c1",
    "grants": [
      {
        "minutes_left": 42,
        "tool": "web-search"
      }
    ]
  }
}
```

## Errors and recovery

| Code / boundary | Meaning | Recovery |
|---|---|---|
| HTTP 401 | Missing/invalid token while authentication is enabled | Supply the configured token; a CEP params change cannot repair authentication |
| `-32602` / typed params | Missing required fields, wrong JSON types or unknown fields | Correct the request against this page; do not retry the same invalid payload |
| `-32002` / principal | Required scope/owner/root authorization is absent | Inspect `error.data.needs`; use an authorized caller or permitted target |

### Invalid-field example

This is deliberately invalid. The extra field must be removed; it is not an alternate feature toggle.

```text
{
  "jsonrpc": "2.0",
  "id": 90,
  "method": "sessions.grants",
  "params": {
    "session_id": "c1",
    "__unknown_option": true
  }
}
```

The error envelope is `{"jsonrpc":"2.0","id":90,"error":{"code":-32602,"message":"...","data":{"type":"invalid_params", "errors":[...]}}}`. Exact message and field diagnostics are generated by typed deserialization; callers should use codes and structured data, not match a sentence.

## cURL

Save one valid request above as `request.json`:

```bash
curl --fail-with-body http://127.0.0.1:8000/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $CLUAIZ_TOKEN" \
  --data-binary @request.json
```

## Python

Install `requests` in your client environment. This executes the basic request; edit `params` for a different valid case.

```python
import json
import os
import requests

payload = json.loads(r'''{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.grants",
  "params": {
    "session_id": "c1"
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
    raise RuntimeError(json.dumps(reply["error"], ensure_ascii=False))
print(reply["result"])
```

## JavaScript / Node.js

Use an owner token only in a trusted client. Do not ship it inside a public web page.

```javascript
const payload = {
  "id": 1,
  "jsonrpc": "2.0",
  "method": "sessions.grants",
  "params": {
    "session_id": "c1"
  }
};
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

This method does not grant anything and has no tool filter. Grants can expire or be revoked between a read and execution. Use approvals.list for pending requests and sessions.revoke_grants to revoke remembered session permission.

- [`approvals.list`](../../agents-tools/approvals/approvals.list.md): use its separate documented contract.
- [`sessions.revoke_grants`](sessions.revoke_grants.md): use its separate documented contract.
- [`session.tools`](../session/session.tools.md): use its separate documented contract.

## Implementation reference

- [api/src/cep/methods/sessions.rs](../../../../../api/src/cep/methods/sessions.rs)
