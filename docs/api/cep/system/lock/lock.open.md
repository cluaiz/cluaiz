---
method: "lock.open"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "lock"
summary: "Opens a locked thing for the caller until they did not use it for `open_minutes`, called `lock.close`, or the Engine started again"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "secret"
    type: "string"
    req: true
    desc: "The PIN or pattern"
    example: "4821"
  - name: "thing"
    type: "string"
    req: true
    desc: "`chat:<session id>`, `project:<id>` or `org:<id>`"
    example: "chat:s_20270102_101500_k3p9"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "lock.open",
    "params": {
      "secret": "4821",
      "thing": "chat:s_20270102_101500_k3p9"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "open_minutes": 15,
      "thing": "chat:s_20270102_101500_k3p9"
    }
  }
errors:
  - code: -32002
    type: "wrong_pin"
    when: "The PIN or pattern is wrong; `data.tries_left` before a wait"
  - code: -32002
    type: "pin_wait"
    when: "Too many wrong tries: nothing is looked at for `data.wait_seconds` (30 s after the fifth, then 1, 5, 15 and 60 minutes)"
  - code: -32005
    type: "no_pin"
    when: "The caller has no PIN yet"
  - code: -32005
    type: "not_locked"
    when: "The caller has not locked it"
---

# lock.open

Opens a locked thing for the caller. Each use of it starts the time again; after `open_minutes` without use it is closed by itself.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `lock.open` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a person gives the PIN, no AI tool |
| Idempotent | No |
| Side effects | The caller can use the thing |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the PIN
2. Keep in memory that the thing is open for the caller
3. Return after how many minutes without use it closes

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the PIN"]
    P0 --> P1["Keep in memory that the thing is open for the caller"]
    P1 --> P2["Return after how many minutes without use it closes"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `thing` | string | Yes | `chat:<session id>`, `project:<id>` or `org:<id>` |
| `secret` | string | Yes | The PIN or pattern |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "lock.open",
  "params": {
    "thing": "chat:s_20270102_101500_k3p9",
    "secret": "4821"
  }
}
```

## Response and field meanings

The result holds what the last step of How it works returns. The example shows the shape; ids and times depend on your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "thing": "chat:s_20270102_101500_k3p9",
    "open_minutes": 15
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a value has the wrong form or a field is unknown | Fix the request against the Parameters table |
| `-32002` / `wrong_pin` | The PIN or pattern is wrong; `data.tries_left` before a wait | Ask for it again |
| `-32002` / `pin_wait` | Too many wrong tries; `data.wait_seconds` | Wait that long. The right PIN is not looked at before either |
| `-32005` / `no_pin` | The caller has no PIN yet | Make one with `lock.set_up` |
| `-32005` / `not_locked` | The caller has not locked it | Look at `lock.status` |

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
  "method": "lock.open",
  "params": {
    "thing": "chat:s_20270102_101500_k3p9",
    "secret": "4821"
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
  "method": "lock.open",
  "params": {
    "thing": "chat:s_20270102_101500_k3p9",
    "secret": "4821"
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

It is open for all devices and programs that use the key of the caller, and for nobody else. That it is open is not saved: after a start of the Engine everything is locked again.

- [`lock.status`](lock.status.md)
- [`lock.set_up`](lock.set_up.md)
- [`lock.change`](lock.change.md)
- [`lock.settings`](lock.settings.md)
- [`lock.check`](lock.check.md)
- [`lock.add`](lock.add.md)
- [`lock.delete`](lock.delete.md)
- [`lock.close`](lock.close.md)
- [`lock.turn_off`](lock.turn_off.md)

## Implementation reference

- [api/src/cep/methods/lock.rs](../../../../../api/src/cep/methods/lock.rs)
- [agents/src/memory/lock.rs](../../../../../agents/src/memory/lock.rs)
