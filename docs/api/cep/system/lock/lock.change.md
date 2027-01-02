---
method: "lock.change"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "lock"
summary: "A new PIN or pattern, with the one until now or with the recovery code. What is locked stays locked and keeps its content. After the recovery code there is a new code"
scope: "write"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "kind"
    type: "\"pin\" | \"pattern\""
    req: true
    desc: "`pin` or `pattern`, for the new one"
    example: "pattern"
  - name: "new_secret"
    type: "string"
    req: true
    desc: "The new PIN or pattern"
    example: "14789"
  - name: "recovery_code"
    type: "string | null"
    req: false
    desc: "In place of `secret`: the recovery code from `lock.set_up`"
    example: "7KQM-2FXD-PA9R-WT4H"
  - name: "secret"
    type: "string | null"
    req: false
    desc: "The PIN or pattern until now"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "lock.change",
    "params": {
      "kind": "pattern",
      "new_secret": "14789",
      "recovery_code": "7KQM-2FXD-PA9R-WT4H"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "changed": true,
      "recovery_code": "M3VC-8HTE-XJ6Y-RB2N"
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
  - code: -32602
    type: "invalid_params"
    when: "Send `secret` or `recovery_code`, not both; or the new one has the wrong form"
---

# lock.change

Changes the PIN or pattern, or takes the other kind. The proof is the one until now, or the recovery code. What is locked stays locked and keeps its content.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `lock.change` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a person gives the PIN, no AI tool |
| Idempotent | No |
| Side effects | Saves the new PIN as a hash |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the form of the new one
2. Check the PIN until now, or the recovery code
3. Save the new hash, and after a recovery code a new recovery code too
4. Return the new recovery code, or null

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the form of the new one"]
    P0 --> P1["Check the PIN until now, or the recovery code"]
    P1 --> P2["Save the new hash, and after a recovery code a new recovery …"]
    P2 --> P3["Return the new recovery code, or null"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `kind` | string | Yes | `pin` or `pattern`, for the new one |
| `new_secret` | string | Yes | The new PIN or pattern |
| `secret` | string | No | The PIN or pattern until now |
| `recovery_code` | string | No | In place of `secret`: the recovery code from `lock.set_up` |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "lock.change",
  "params": {
    "kind": "pattern",
    "new_secret": "14789",
    "recovery_code": "7KQM-2FXD-PA9R-WT4H"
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
    "changed": true,
    "recovery_code": "M3VC-8HTE-XJ6Y-RB2N"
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
  "method": "lock.change",
  "params": {
    "kind": "pattern",
    "new_secret": "14789",
    "recovery_code": "7KQM-2FXD-PA9R-WT4H"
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
  "method": "lock.change",
  "params": {
    "kind": "pattern",
    "new_secret": "14789",
    "recovery_code": "7KQM-2FXD-PA9R-WT4H"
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

Send `secret` or `recovery_code`, not both. A recovery code works once: the reply has the next one. Small letters and missing dashes in it are accepted. Wrong recovery codes count as wrong tries.

- [`lock.status`](lock.status.md)
- [`lock.set_up`](lock.set_up.md)
- [`lock.settings`](lock.settings.md)
- [`lock.check`](lock.check.md)
- [`lock.add`](lock.add.md)
- [`lock.delete`](lock.delete.md)
- [`lock.open`](lock.open.md)
- [`lock.close`](lock.close.md)
- [`lock.turn_off`](lock.turn_off.md)

## Implementation reference

- [api/src/cep/methods/lock.rs](../../../../../api/src/cep/methods/lock.rs)
- [agents/src/memory/lock.rs](../../../../../agents/src/memory/lock.rs)
