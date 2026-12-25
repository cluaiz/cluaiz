---
method: "voice.input"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Send the next packet of microphone audio"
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
  - name: "epoch"
    type: "integer"
    req: true
    desc: "The current epoch: `voice.pause` raises it"
    example: 1
  - name: "final"
    type: "boolean"
    req: true
    desc: "The last packet of what was said: the turn starts"
    example: true
  - name: "heard"
    type: "string[]"
    req: false
    desc: "With the final packet: texts your app read aloud outside the call while this was recorded, or up to a second before. A recording that only repeats one of them is ignored. At most 8 of 4096 characters"
    example: null
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "pcm_b64"
    type: "string"
    req: true
    desc: "Mono PCM16LE at 16 kHz in base64: 512 to 4096 samples in steps of 512; the final packet may be shorter, or empty after other packets"
    example: "AAA="
  - name: "seq"
    type: "integer"
    req: true
    desc: "The packet number, from 1 in each epoch"
    example: 1
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.input",
    "params": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "epoch": 1,
      "final": true,
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "pcm_b64": "AAA=",
      "seq": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "accepted_seq": 1,
      "credit_frames": 8
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
  - code: -32005
    type: "packet_gap"
    when: "Not the next packet; `data.expected_seq` is its number"
  - code: -32005
    type: "packet_conflict"
    when: "This packet number had other content"
  - code: -32005
    type: "stale_epoch"
    when: "The packet is from before a pause; `data.epoch` is the current epoch"
  - code: -32005
    type: "not_listening"
    when: "The call answers or is paused (`data.state`)"
  - code: -32005
    type: "too_long"
    when: "60 s are recorded: send a final packet"
  - code: -32005
    type: "invalid_packet"
    when: "Not whole frames of 512 samples, or more than 8"
---

# voice.input

Sends microphone audio in numbered packets while the user speaks. The packet with `final: true` starts the turn: the speech is recognised, answered and spoken.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.input` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Adds audio to the call; the final packet starts one turn |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the call, the epoch and the packet number
2. Keep the samples; a repeated packet is accepted once
3. On the final packet, start the turn and answer at once: its results come through `voice.events`

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the call, the epoch and the packet number"]
    P0 --> P1["Keep the samples; a repeated packet is accepted once"]
    P1 --> P2["On the final packet, start the turn and answer at once: its results come through voice.events"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `call_id` | string | Yes | From `voice.start` |
| `epoch` | integer | Yes | The current epoch: `voice.pause` raises it |
| `final` | boolean | Yes | The last packet of what was said: the turn starts |
| `heard` | array | No | With the final packet: texts your app read aloud outside the call while this was recorded, or up to a second before. A recording that only repeats one of them is ignored. At most 8 of 4096 characters. See [Echo](README.md#echo) |
| `lease_id` | string | Yes | From `voice.start` |
| `pcm_b64` | string | Yes | Mono PCM16LE at 16 kHz in base64: 512 to 4096 samples in steps of 512; the final packet may be shorter, or empty after other packets |
| `seq` | integer | Yes | The packet number, from 1 in each epoch |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.input",
  "params": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "epoch": 1,
    "final": true,
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "pcm_b64": "AAA=",
    "seq": 1
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "accepted_seq": 1,
    "credit_frames": 8
  }
}
```

| Field | Meaning |
|---|---|
| `accepted_seq` | The packet that is stored |
| `credit_frames` | How many frames of 512 samples the next packet may hold |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32004` / `call_not_found` | The call ended, expired, was taken over, or belongs to someone else | Start a new call with `voice.start`. On a poll that was open, the call has just ended |
| `-32005` / `packet_gap` | Not the next packet; `data.expected_seq` is its number | Go on from the packet `data.expected_seq` |
| `-32005` / `packet_conflict` | This packet number had other content | Number each new packet once; send the same bytes when a packet is repeated |
| `-32005` / `stale_epoch` | The packet is from before a pause; `data.epoch` is the current epoch | Drop recorded packets and go on with `data.epoch` from `seq` 1 |
| `-32005` / `not_listening` | The call answers or is paused (`data.state`) | Stop recording until `voice.events` shows `state: "listening"` |
| `-32005` / `too_long` | 60 s are recorded: send a final packet | Send an empty packet with `final: true`; what was recorded is answered |
| `-32005` / `invalid_packet` | Not whole frames of 512 samples, or more than 8 | Send whole frames of 512 samples, at most 8 in one packet |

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

A packet also interrupts the report of a job that has no sound yet: the user goes first, and the report comes again ([Jobs](README.md#jobs)). One utterance is 60 s at most. A packet holds 512 to 4096 samples (32 to 256 ms). The audit log gets one line for each turn (the `final` packet) and one for each refused packet.

- [`voice.events`](voice.events.md)
- [`voice.pause`](voice.pause.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
