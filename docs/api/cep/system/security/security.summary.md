---
method: "security.summary"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Per key and per client address: requests, denials, counts per result and last seen; an address that never signed in with a valid key is known: false"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params: []
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.summary",
    "params": {}
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "ips": {
        "192.168.1.20": {
          "denied": 3,
          "known": false,
          "last_seen": "2026-12-06T10:01:00.000Z",
          "requests": 3,
          "results": {
            "bad_key": 3
          }
        }
      },
      "keys": {
        "ci-bot": {
          "denied": 1,
          "last_seen": "2026-12-06T10:02:00.000Z",
          "requests": 12,
          "results": {
            "ok": 11,
            "rate_limited": 1
          }
        }
      }
    }
  }
errors: []
---

# security.summary

Counts the access log per key and per client address: requests, denials, a count per result and the time last seen. An address that never signed in with a valid key is marked `known: false`, so an address that only sent wrong keys stands out. It reads the current `access.jsonl`; with `auth.access_log` = `denials` (the default) only refused requests are counted, so set it to `all` to count every request.

Related: [`security.access`](security.access.md), [`security.alerts`](security.alerts.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `security.summary` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the access log totals
2. Return per key and per client address: requests, denials, results and last seen

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the access log totals"]
    P0 --> P1["Return per key and per client address: requests, denials, results …"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

This method takes no parameters. Send `"params": {}`; any other field is refused (`-32602`).

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "security.summary",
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
    "ips": {
      "192.168.1.20": {
        "denied": 3,
        "known": false,
        "last_seen": "2026-12-06T10:01:00.000Z",
        "requests": 3,
        "results": {
          "bad_key": 3
        }
      }
    },
    "keys": {
      "ci-bot": {
        "denied": 1,
        "last_seen": "2026-12-06T10:02:00.000Z",
        "requests": 12,
        "results": {
          "ok": 11,
          "rate_limited": 1
        }
      }
    }
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a type is wrong or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The caller is not the owner (`data.needs: "owner"`) | Call with the owner token |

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
  "method": "security.summary",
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
  "method": "security.summary",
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

Owner only, not offered through MCP. An address that never used a valid key is `known: false`.

- [`security.access`](security.access.md)
- [`security.alerts`](security.alerts.md)
- [`security.alerts_read`](security.alerts_read.md)

## Implementation reference

- [api/src/cep/methods/security.rs](../../../../../api/src/cep/methods/security.rs)
