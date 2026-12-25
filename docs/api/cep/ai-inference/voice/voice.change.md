---
method: "voice.change"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Change how the open call talks"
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
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "speed"
    type: "number | null"
    req: false
    desc: "As in the settings of `voice.start`. It counts from the next sentence that is made"
    example: 1.2
  - name: "update_after_ms"
    type: "integer | null"
    req: false
    desc: "As in the settings of `voice.start`"
    example: 60000
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.change",
    "params": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "speed": 1.2,
      "update_after_ms": 60000
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "speed": 1.2,
      "update_after_ms": 60000
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
---

# voice.change

Changes settings of the open call: how fast the voice speaks, and how long it is quiet before it tells what the running jobs do. A field that is left out stays as it is. The other settings of `voice.start` stay for the whole call.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.change` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Counts for this call only; the settings of the Engine stay |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the values, and that the speech model has a speed
2. Keep them for the rest of the call

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the values, and that the speech model has a speed"]
    P0 --> P1["Keep them for the rest of the call"]
    P1 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `call_id` | string | Yes | From `voice.start` |
| `lease_id` | string | Yes | From `voice.start` |
| `speed` | number \| null | No | As in the settings of `voice.start`. It counts from the next sentence that is made |
| `update_after_ms` | integer \| null | No | As in the settings of `voice.start` |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.change",
  "params": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "speed": 1.2,
    "update_after_ms": 60000
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "speed": 1.2,
    "update_after_ms": 60000
  }
}
```

| Field | Meaning |
|---|---|
| `speed` | The speed in use |
| `update_after_ms` | The pause in use, 0 = never |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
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

It has no command number and may be sent in every state. A sentence that is already made keeps its speed.

- [`voice.start`](voice.start.md)
- [`audio.voices`](../audio/audio.voices.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
