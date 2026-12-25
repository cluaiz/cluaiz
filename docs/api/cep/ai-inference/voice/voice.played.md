---
method: "voice.played"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Report how much of a chunk was heard"
scope: "exec"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "call_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000001"
  - name: "chunk"
    type: "integer"
    req: true
    desc: "The chunk, in order"
    example: 1
  - name: "complete"
    type: "boolean"
    req: true
    desc: "The whole chunk was heard"
    example: true
  - name: "generation"
    type: "integer"
    req: true
    desc: "The generation the chunk came with"
    example: 1
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "samples"
    type: "integer"
    req: true
    desc: "Samples of this chunk that were heard so far"
    example: 32
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.played",
    "params": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "chunk": 1,
      "complete": true,
      "generation": 1,
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "samples": 32
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "samples": 32,
      "through_chunk": 1
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
  - code: -32005
    type: "stale_turn"
    when: "The turn is over; drop its chunks"
  - code: -32005
    type: "chunk_out_of_order"
    when: "Not the next chunk; `data.expected_chunk` is"
  - code: -32005
    type: "invalid_samples"
    when: "Fewer samples than before, or more than the chunk has"
---

# voice.played

Tells the Engine how much of a chunk the user has heard. The Engine sends at most 2 s ahead, so these reports let the next chunks through. After the last chunk the call listens again.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.played` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Moves the playback position; the last complete chunk ends the turn |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the generation and the order of the chunks
2. Move the position; a repeated report is accepted once
3. After the last chunk, send `voice.listen` and listen again

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the generation and the order of the chunks"]
    P0 --> P1["Move the position; a repeated report is accepted once"]
    P1 --> P2["After the last chunk, send voice.listen and listen again"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `call_id` | string | Yes | From `voice.start` |
| `chunk` | integer | Yes | The chunk, in order |
| `complete` | boolean | Yes | The whole chunk was heard |
| `generation` | integer | Yes | The generation the chunk came with |
| `lease_id` | string | Yes | From `voice.start` |
| `samples` | integer | Yes | Samples of this chunk that were heard so far |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.played",
  "params": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "chunk": 1,
    "complete": true,
    "generation": 1,
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "samples": 32
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "samples": 32,
    "through_chunk": 1
  }
}
```

| Field | Meaning |
|---|---|
| `through_chunk` | The reported chunk |
| `samples` | The reported samples |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32004` / `call_not_found` | The call ended, expired, was taken over, or belongs to someone else | Start a new call with `voice.start`. On a poll that was open, the call has just ended |
| `-32005` / `stale_turn` | The turn is over; drop its chunks | Drop the audio of that turn; `voice.events` names the current one |
| `-32005` / `chunk_out_of_order` | Not the next chunk; `data.expected_chunk` is | Report the chunk `data.expected_chunk` first |
| `-32005` / `invalid_samples` | Fewer samples than before, or more than the chunk has | Count the samples of this chunk that were played, from its start |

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

Report a chunk when it was played, not when it arrived. Accepted reports are not written to the audit log; refused ones are.

- [`voice.events`](voice.events.md)
- [`voice.interrupt`](voice.interrupt.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
