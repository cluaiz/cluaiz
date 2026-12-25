---
method: "voice.interrupt"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Stop the current turn and listen again"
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
  - name: "cmd"
    type: "integer"
    req: true
    desc: "The number of this command, from 1: pause, resume and interrupt count together"
    example: 1
  - name: "generation"
    type: "integer"
    req: true
    desc: "The generation of that turn"
    example: 1
  - name: "lease_id"
    type: "string"
    req: true
    desc: "From `voice.start`"
    example: "00000000-0000-4000-8000-000000000002"
  - name: "reason"
    type: "\"manual\" | \"speech\""
    req: true
    desc: "What stopped it"
    example: "manual"
  - name: "request_id"
    type: "string"
    req: true
    desc: "A new ID for each command. The same command again returns its first answer"
    example: "stop"
  - name: "turn"
    type: "integer"
    req: true
    desc: "The turn to stop"
    example: 1
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.interrupt",
    "params": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "cmd": 1,
      "generation": 1,
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "reason": "manual",
      "request_id": "stop",
      "turn": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "epoch": 1,
      "state": "listening",
      "stopped_generation": 1
    }
  }
errors:
  - code: -32004
    type: "call_not_found"
    when: "The call ended, expired, was taken over, or belongs to someone else"
  - code: -32005
    type: "cmd_out_of_order"
    when: "Not the next command number; `data.expected_cmd` is"
  - code: -32005
    type: "request_conflict"
    when: "This `cmd` or `request_id` was used for another command"
  - code: -32005
    type: "stale_turn"
    when: "Not the current turn (`data.turn`, `data.generation`)"
---

# voice.interrupt

Stops the current turn: recognition, answer and speech end, and the call listens again. Send it when the user presses stop, or starts to talk over the answer.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.interrupt` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Stops the models of the turn and drops its unplayed audio |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check the command number
2. Check that `turn` and `generation` are the current ones, so a late stop never ends the next turn
3. Stop the turn, send `voice.stop` and listen again

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check the command number"]
    P0 --> P1["Check that turn and generation are the current ones, so a late stop never ends the next turn"]
    P1 --> P2["Stop the turn, send voice.stop and listen again"]
    P2 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `call_id` | string | Yes | From `voice.start` |
| `cmd` | integer | Yes | The number of this command, from 1: pause, resume and interrupt count together |
| `generation` | integer | Yes | The generation of that turn |
| `lease_id` | string | Yes | From `voice.start` |
| `reason` | "manual" \| "speech" | Yes | What stopped it |
| `request_id` | string | Yes | A new ID for each command. The same command again returns its first answer |
| `turn` | integer | Yes | The turn to stop |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.interrupt",
  "params": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "cmd": 1,
    "generation": 1,
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "reason": "manual",
    "request_id": "stop",
    "turn": 1
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "epoch": 1,
    "state": "listening",
    "stopped_generation": 1
  }
}
```

| Field | Meaning |
|---|---|
| `state` | The state after the command |
| `epoch` | The current microphone period |
| `stopped_generation` | The generation that was stopped, or null |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32004` / `call_not_found` | The call ended, expired, was taken over, or belongs to someone else | Start a new call with `voice.start`. On a poll that was open, the call has just ended |
| `-32005` / `cmd_out_of_order` | Not the next command number; `data.expected_cmd` is | Use `data.expected_cmd` |
| `-32005` / `request_conflict` | This `cmd` or `request_id` was used for another command | Use a new `request_id` |
| `-32005` / `stale_turn` | Not the current turn (`data.turn`, `data.generation`) | Drop the audio of that turn; `voice.events` names the current one |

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

`cmd` counts the interrupt, pause and resume commands of a call together, from 1. A refused command uses its number too, so the next command has the next one. The same command sent again returns its first answer. The chat keeps what the client was given until the stop: the text of all `answer.delta` events joined, or an empty reply. After an interrupt no `answer.final` is sent.

With the reason `speech` nothing the user said is lost: when the chat has not written the question yet, the next turn holds its words, or its sound, before the new ones. The question in the chat may therefore begin with words of the turn that was stopped. When the new sound holds no clear words, the stopped question is answered. With `manual` the stopped words are dropped. Jobs go on in both cases.

- [`voice.events`](voice.events.md)
- [`voice.pause`](voice.pause.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
