---
method: "voice.events"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Wait for what happens in the call: text, state and speech to play"
scope: "read"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: true
params:
  - name: "after"
    type: "integer | null"
    req: false
    desc: "`next` of the last reply: events after it are returned (default 0)"
    example: 2
  - name: "after_chunk"
    type: "integer | null"
    req: false
    desc: "The last chunk you have, with its `generation`: only later chunks are returned. Without it the unacknowledged chunks are sent again"
    example: 4
  - name: "call_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000001"
  - name: "generation"
    type: "integer | null"
    req: false
    desc: "The generation `after_chunk` belongs to; chunks of a newer one are returned from its first"
    example: 1
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "limit"
    type: "integer | null"
    req: false
    desc: "Most events in one reply, 1 to 64 (default 32)"
    example: 16
  - name: "wait_ms"
    type: "integer | null"
    req: false
    desc: "Wait this long for something new, up to 30000 (default 0)"
    example: 10000
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.events",
    "params": {
      "after": 2,
      "after_chunk": 4,
      "call_id": "00000000-0000-4000-8000-000000000001",
      "generation": 1,
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "limit": 16,
      "wait_ms": 10000
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "audio": [],
      "epoch": 1,
      "events": [
        {
          "data": {
            "text": "It is noon."
          },
          "generation": 1,
          "id": 3,
          "type": "answer.final"
        }
      ],
      "generation": 1,
      "latest": 3,
      "next": 3,
      "state": "processing",
      "turn": 1
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
  - code: -32005
    type: "cursor_expired"
    when: "`after` is older than the events the Engine keeps; go on from `data.latest`"
---

# voice.events

Returns what happened in the call after a cursor: the recognised text, the answer, state changes, and chunks of speech to play. With `wait_ms` the request waits until there is something new, so one open request follows the call.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.events` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `read` |
| MCP | Not offered to MCP clients |
| Idempotent | Yes |
| Side effects | Keeps the call open; changes nothing else |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Return the events after `after`, up to `limit`
2. When all events are returned, add the chunks after `after_chunk`: at most 2 s that were not yet reported as played
3. With nothing new, wait up to `wait_ms` and look again. While the client has enough to play, collect new sound for up to half a second

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Return the events after after, up to limit"]
    P0 --> P1["When all events are returned, add the chunks after after_chunk: at most 2 s that were not yet reported as played"]
    P1 --> P2["With nothing new, wait up to wait_ms and look again. While the client has enough to play, collect new sound for up to half a second"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `after` | integer \| null | No | `next` of the last reply: events after it are returned (default 0) |
| `after_chunk` | integer \| null | No | The last chunk you have, with its `generation`: only later chunks are returned. Without it the unacknowledged chunks are sent again |
| `call_id` | string | Yes | From `voice.start` |
| `generation` | integer \| null | No | The generation `after_chunk` belongs to; chunks of a newer one are returned from its first |
| `lease_id` | string | Yes | From `voice.start` |
| `limit` | integer \| null | No | Most events in one reply, 1 to 64 (default 32) |
| `wait_ms` | integer \| null | No | Wait this long for something new, up to 30000 (default 0) |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.events",
  "params": {
    "after": 2,
    "after_chunk": 4,
    "call_id": "00000000-0000-4000-8000-000000000001",
    "generation": 1,
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "limit": 16,
    "wait_ms": 10000
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "audio": [],
    "epoch": 1,
    "events": [
      {
        "data": {
          "text": "It is noon."
        },
        "generation": 1,
        "id": 3,
        "type": "answer.final"
      }
    ],
    "generation": 1,
    "latest": 3,
    "next": 3,
    "state": "processing",
    "turn": 1
  }
}
```

| Field | Meaning |
|---|---|
| `events[]` | `id`, `type`, `generation` and `data`; the types are in the [overview](README.md#events), those of background jobs under [Jobs](README.md#jobs) |
| `audio[]` | `chunk`, `rate` (samples per second), `pcm_b64` (mono PCM16LE), `last` and `sentence` (the number of the `answer.delta` it says) |
| `next` | Send it as `after` in the next request |
| `latest` | The newest event |
| `state` | `listening`, `processing`, `speaking` or `paused` |
| `epoch, turn, generation` | The current microphone period and turn; 0 without a turn |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32004` / `call_not_found` | The call ended, expired, was taken over, or belongs to someone else | Start a new call with `voice.start`. On a poll that was open, the call has just ended |
| `-32005` / `cursor_expired` | `after` is older than the events the Engine keeps; go on from `data.latest` | Set `after` to `data.latest`; the chat log has the texts that were missed |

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

The Engine keeps the last 512 events of a call and all events of the current turn; of `answer.partial` and `transcript.partial` only the newest. So `id` can have gaps: go on from `next`. While the client has half a second or more to play, a little new sound is collected for up to half a second, so about two requests a second follow a spoken answer. Chunks count from 1 in every generation. Without `after_chunk` and `generation`, chunks that were not reported as played are sent again, at the latest one second after the request began, which lets a client recover from a lost reply. A waiting request is answered at once when the Engine shuts down.

- [`voice.played`](voice.played.md)
- [`voice.input`](voice.input.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
