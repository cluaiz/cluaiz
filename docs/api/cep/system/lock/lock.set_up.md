---
method: "lock.set_up"
transport: "POST /v1/cep"
category: "system"
category_title: "System & Infrastructure"
group: "lock"
summary: "The first PIN or pattern of the caller, for everything they lock. The recovery code in the reply is shown this once"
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
    desc: "`pin` or `pattern`"
    example: "pin"
  - name: "secret"
    type: "string"
    req: true
    desc: "The PIN (4 to 12 digits), or the dots of the pattern in their order (4 to 9 different digits 1 to 9)"
    example: "4821"
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "lock.set_up",
    "params": {
      "kind": "pin",
      "secret": "4821"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "recovery_code": "7KQM-2FXD-PA9R-WT4H"
    }
  }
errors:
  - code: -32005
    type: "pin_exists"
    when: "There is one already: `lock.change`"
  - code: -32602
    type: "invalid_params"
    when: "Not 4 to 12 digits, or not 4 to 9 different dots"
---

# lock.set_up

Makes the first PIN or pattern of the caller. It is one for everything they lock. The reply holds a recovery code: with it a forgotten PIN is changed by `lock.change`. It is shown this once, because the Engine keeps only its hash.

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `lock.set_up` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `write` |
| MCP | Not offered to MCP clients: a person gives the PIN, no AI tool |
| Idempotent | No |
| Side effects | Saves the PIN as a hash |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the form of the PIN or pattern
2. Refuse when the caller has one already
3. Hash it and a new recovery code with Argon2id and save both
4. Return the recovery code

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the form of the PIN or pattern"]
    P0 --> P1["Refuse when the caller has one already"]
    P1 --> P2["Hash it and a new recovery code with Argon2id and save both"]
    P2 --> P3["Return the recovery code"]
    P3 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `kind` | string | Yes | `pin` or `pattern` |
| `secret` | string | Yes | The PIN (4 to 12 digits), or the dots of the pattern in their order (4 to 9 different digits 1 to 9) |

Unknown parameters are refused (`-32602`).

## Request examples

Replace ids with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "lock.set_up",
  "params": {
    "kind": "pin",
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
    "recovery_code": "7KQM-2FXD-PA9R-WT4H"
  }
}
```

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` (typed) | A required field is missing, a value has the wrong form or a field is unknown | Fix the request against the Parameters table |
| `-32005` / `pin_exists` | There is one already | Change it with `lock.change` |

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
  "method": "lock.set_up",
  "params": {
    "kind": "pin",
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
  "method": "lock.set_up",
  "params": {
    "kind": "pin",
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

The dots of a pattern are numbered 1 to 9 from the top left, row by row; `14789` is an L. Without the PIN and without the recovery code the lock can be ended only by deleting `config/locks.json` on the machine of the Engine: the lock keeps other users, programs and AI tools out, it does not encrypt the files.

- [`lock.status`](lock.status.md)
- [`lock.change`](lock.change.md)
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
