---
method: "voice.end"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "End the call"
scope: "exec"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "call_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000001"
  - name: "cmd"
    type: "integer | null"
    req: false
    desc: "Accepted from clients that number every command; any number ends the call"
    example: null
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "request_id"
    type: "string | null"
    req: false
    desc: "Accepted like `cmd`; a repeated end succeeds without it"
    example: null
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.end",
    "params": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "lease_id": "00000000-0000-4000-8000-000000000002"
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "state": "ended"
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
---

# voice.end

Ends the call, stops its current turn and frees its place. The chat keeps every text of the call.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.end` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | Yes |
| Side effects | Closes the call |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the call belongs to the caller
2. Stop the turn and close the call; a poll that waits returns `call_not_found`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the call belongs to the caller"]
    P0 --> P1["Stop the turn and close the call; a poll that waits returns call_not_found"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `call_id` | string | Yes | From `voice.start` |
| `cmd` | integer \| null | No | Accepted from clients that number every command; any number ends the call |
| `lease_id` | string | Yes | From `voice.start` |
| `request_id` | string \| null | No | Accepted like `cmd`; a repeated end succeeds without it |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.end",
  "params": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "lease_id": "00000000-0000-4000-8000-000000000002"
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "state": "ended"
  }
}
```

| Field | Meaning |
|---|---|
| `state` | `ended` |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `call_not_found` | The call ended, expired, was taken over, or belongs to someone else | Start a new call with `voice.start`. On a poll that was open, the call has just ended |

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

payload = json.load(open("request.json", encoding="utf-8"))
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
import { readFile } from "node:fs/promises";

const response = await fetch("http://127.0.0.1:8000/v1/cep", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: await readFile("request.json", "utf8"),
});
const reply = await response.json();
if (reply.error) throw new Error(JSON.stringify(reply.error));
console.log(reply.result);
```

## Limits, state and related operations

It works even when the key or the chat no longer allows a call. A repeated end succeeds for `voice.lease_seconds`. Background jobs of the chat go on.

- [`voice.start`](voice.start.md)
- [`work.status`](../../agents-tools/work/work.status.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
