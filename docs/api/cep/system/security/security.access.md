---
method: "security.access"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Access log lines (time, key or unknown, client address, user agent, route, result), newest first, with filters; never a key or a body"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "from"
    type: "string | null"
    req: false
    desc: "RFC 3339 UTC (`2026-12-06T10:00:00Z`): lines at or after"
    example: null
  - name: "ip"
    type: "string | null"
    req: false
    desc: "Only this client address"
    example: null
  - name: "key"
    type: "string | null"
    req: false
    desc: "Only this key name (`unknown` for wrong keys)"
    example: null
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "How many of the newest matching lines (default 100, at most 1000)"
    example: 1
  - name: "result"
    type: "string | null"
    req: false
    desc: "Only this result: ok, bad_key, expired, rate_limited, source_denied, scope_denied, app_denied"
    example: "bad_key"
  - name: "to"
    type: "string | null"
    req: false
    desc: "RFC 3339 UTC: lines before"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.access",
    "params": {
      "limit": 1,
      "result": "bad_key"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "lines": [
        {
          "ip": "192.168.1.20",
          "key": "unknown",
          "result": "bad_key",
          "route": "/v1/models",
          "ts": "2026-12-06T10:01:00.000Z",
          "user_agent": "curl/8.4"
        }
      ]
    }
  }
errors:
  - code: -32602
    type: "invalid_params"
    when: "`result` is not a known result"
---

# security.access

Reads the access log: one line per sign-in outcome of a request that used an API key or a wrong key. Each line has the time, the key name (or `unknown`), the client address (or `local` for the native pipe), the user agent, the route (or the CEP method for a refused call) and the result: `ok`, `bad_key`, `expired`, `rate_limited`, `source_denied`, `scope_denied` or `app_denied`. The log never holds a key, a hash of a key or a request body.

What is written depends on the setting `auth.access_log`: `denials` (default, refused requests only), `all` or `off`. The file is `access.jsonl` in the Cluaiz home, rotated at 10 MB with 3 old files kept; this method reads the current file.

## Filters

All are optional and combine: `key`, `ip`, `result`, `from` (at or after) and `to` (before), both RFC 3339 in UTC such as `2026-12-06T10:00:00Z`. `limit` is 100 by default, at most 1000. Lines come newest first.

Rate limits do not count from this log. They count from in-memory counters that are exact per window, so the log can be off or rotated without changing any limit.

Related: [`security.summary`](security.summary.md), [`security.alerts`](security.alerts.md), [`system.audit`](../system/system.audit.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `security.access` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Refuse an unknown `result`
2. Read the access log with the key, address, result and time filters
3. Return at most `limit` lines (default 100), newest first

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Refuse an unknown result"]
    P0 --> P1["Read the access log with the key, address, result and time filters"]
    P1 --> P2["Return at most limit lines (default 100), newest first"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `from` | string \| null | No | RFC 3339 UTC (`2026-12-06T10:00:00Z`): lines at or after |
| `ip` | string \| null | No | Only this client address |
| `key` | string \| null | No | Only this key name (`unknown` for wrong keys) |
| `limit` | integer \| null | No | How many of the newest matching lines (default 100, at most 1000) |
| `result` | string \| null | No | Only this result: ok, bad_key, expired, rate_limited, source_denied, scope_denied, app_denied |
| `to` | string \| null | No | RFC 3339 UTC: lines before |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "security.access",
  "params": {
    "limit": 1,
    "result": "bad_key"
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
    "lines": [
      {
        "ip": "192.168.1.20",
        "key": "unknown",
        "result": "bad_key",
        "route": "/v1/models",
        "ts": "2026-12-06T10:01:00.000Z",
        "user_agent": "curl/8.4"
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
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |
| `-32602` / `invalid_params` | `result` is not a known result | Fix the value named in the message; the same request fails again |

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
  "method": "security.access",
  "params": {
    "limit": 1,
    "result": "bad_key"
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
  "method": "security.access",
  "params": {
    "limit": 1,
    "result": "bad_key"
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

Owner only, not offered through MCP. Lines name a key by its name or `unknown`; a key or a request body is never logged.

- [`security.alerts`](security.alerts.md)
- [`security.alerts_read`](security.alerts_read.md)
- [`security.summary`](security.summary.md)

## Implementation reference

- [api/src/cep/methods/security.rs](../../../../../api/src/cep/methods/security.rs)
