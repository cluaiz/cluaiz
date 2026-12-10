---
method: "security.alerts"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "security"
summary: "Security alerts (rate_limited, bad_key_burst, new_ip, expires_soon), newest first; each is also the event security.alert_raised"
scope: "admin"
execution: "sync"
mcp: false
owner_only: true
destructive: false
idempotent: false
params:
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "How many of the newest (default 100, at most 500)"
    example: null
  - name: "unread_only"
    type: "boolean"
    req: false
    desc: "Only alerts not marked read"
    example: true
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "security.alerts",
    "params": {
      "unread_only": true
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "alerts": [
        {
          "at": "2026-12-06T10:05:00+00:00",
          "id": 3,
          "ip": "192.168.1.30",
          "key": "ci-bot",
          "kind": "new_ip",
          "message": "API key 'ci-bot' was used from a new address 192.168.1.30",
          "read": false
        }
      ]
    }
  }
errors: []
---

# security.alerts

Lists security alerts, newest first. The Engine raises an alert when:

- a key hits one of its request limits (`rate_limited`);
- more than `auth.alert_bad_keys_per_minute` (default 10) wrong keys come from one address in one minute (`bad_key_burst`);
- a key is used from an address it never used before (`new_ip`);
- a key is used within `auth.alert_expiry_days` (default 7) of its expiry (`expires_soon`).

The same alert (kind, key and address) is not raised again within 10 minutes. Each alert is also sent as the Engine event `security.alert_raised`, which clients read with [`system.events`](../system/system.events.md). The App shows these events the way it shows agent notifications, and the CLI shows the list with `cluaiz security alerts`. Alerts are kept in `security-alerts.json` in the Cluaiz home (the newest 500), so they survive a restart; the event ring does not.

`unread_only` returns only alerts not marked read; `limit` is 100 by default, at most 500. Mark alerts read with [`security.alerts_read`](security.alerts_read.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `security.alerts` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `admin`; owner only |
| MCP | Not offered through MCP |
| Idempotent | No |
| Side effects | Changes the state described under How it works |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Read the security alerts, all or unread only
2. Return at most `limit` (default 100, at most 500), newest first

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Read the security alerts, all or unread only"]
    P0 --> P1["Return at most limit (default 100, at most 500), newest first"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `limit` | integer \| null | No | How many of the newest (default 100, at most 500) |
| `unread_only` | boolean | No | Only alerts not marked read |

Unknown parameters are refused (`-32602`). A parameter left out takes the default named in its row; without a named default it does not apply to the call.

## Request examples

Replace ids and paths with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "security.alerts",
  "params": {
    "unread_only": true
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
    "alerts": [
      {
        "at": "2026-12-06T10:05:00+00:00",
        "id": 3,
        "ip": "192.168.1.30",
        "key": "ci-bot",
        "kind": "new_ip",
        "message": "API key 'ci-bot' was used from a new address 192.168.1.30",
        "read": false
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
  "method": "security.alerts",
  "params": {
    "unread_only": true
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
  "method": "security.alerts",
  "params": {
    "unread_only": true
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

Owner only, not offered through MCP. Each alert is also sent as the event `security.alert_raised`.

- [`security.access`](security.access.md)
- [`security.alerts_read`](security.alerts_read.md)
- [`security.summary`](security.summary.md)

## Implementation reference

- [api/src/cep/methods/security.rs](../../../../../api/src/cep/methods/security.rs)
