---
method: "voice.start"
transport: "POST /v1/cep"
category: "ai-inference"
category_title: "AI & Inference Core"
group: "voice"
summary: "Start a push-to-talk call on a chat, with installed speech models"
scope: "exec"
execution: "sync"
mcp: false
owner_only: false
destructive: false
idempotent: false
params:
  - name: "project_id"
    type: "string | null"
    req: false
    desc: "The project of that chat, when it has one"
    example: null
  - name: "request_id"
    type: "string"
    req: true
    desc: "A new ID for each start. The same request again returns the same call"
    example: "begin"
  - name: "session_id"
    type: "string"
    req: true
    desc: "An existing chat the caller may write to"
    example: "chat"
  - name: "settings"
    type: "object"
    req: true
    desc: "The models, the voice and the language of the call"
    example: {"chat":"assistant","language":"fr","stt":"recognizer","tts":"speaker","voice":"default"}
    fields:
      - name: "approval_mode"
        type: "string | null"
        req: false
        desc: "The approval mode of the jobs this call starts: `full_access`, `sandboxed` or `strict`. Never looser than the Engine's own mode, which counts without it"
        example: null
      - name: "chat"
        type: "string"
        req: true
        desc: "A chat model: an installed one, or `<provider>/<model>` of a provider in providers.json"
        example: "assistant"
      - name: "greet_after_ms"
        type: "integer | null"
        req: false
        desc: "Milliseconds of silence at the start of the call before the voice speaks first, in one sentence that fits the chat: 200 to 30000, 0 = never. Without it: `voice.greet_after_ms`"
        example: null
      - name: "language"
        type: "string"
        req: true
        desc: "The language spoken in the call, such as `hi`, `pt-BR` or `zh-Hant`. `coverage` in the reply tells which region or script the models really use"
        example: "fr"
      - name: "languages"
        type: "array | null"
        req: false
        desc: "Languages the user speaks besides, such as `[\"hi\", \"en\"]`, 8 at most. What they say is then recognized in the one of these and `language` it sounds like, again in each turn. Without it: `voice.languages`; with neither, everything is read as `language`. Those the model does not know are left out"
        example: null
      - name: "speed"
        type: "number | null"
        req: false
        desc: "How fast the voice speaks: 0.5 to 2.0, 1.0 is its own pace. Only for a model with `capabilities.speed` in `audio.voices`"
        example: null
      - name: "spoken_instruction"
        type: "string | null"
        req: false
        desc: "How to answer aloud, for this call only: it is not written to the chat"
        example: null
      - name: "stt"
        type: "string"
        req: true
        desc: "An installed speech-to-text model"
        example: "recognizer"
      - name: "tts"
        type: "string"
        req: true
        desc: "An installed text-to-speech model"
        example: "speaker"
      - name: "update_after_ms"
        type: "integer | null"
        req: false
        desc: "Milliseconds nobody talks before the voice says what the running jobs have done meanwhile: 5000 to 600000, 0 = never. Without it: `voice.update_after_ms`"
        example: null
      - name: "voice"
        type: "string"
        req: true
        desc: "A voice of that model, from `audio.voices`"
        example: "default"
  - name: "take_over"
    type: "boolean"
    req: false
    desc: "End your own open call on this chat and start this one: for a client that was reloaded"
    example: null
  - name: "version"
    type: "integer"
    req: true
    desc: "The version of the voice protocol: 1"
    example: 1
request_payload: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "method": "voice.start",
    "params": {
      "request_id": "begin",
      "session_id": "chat",
      "settings": {
        "chat": "assistant",
        "language": "fr",
        "stt": "recognizer",
        "tts": "speaker",
        "voice": "default"
      },
      "version": 1
    }
  }
response: |
  {
    "id": 1,
    "jsonrpc": "2.0",
    "result": {
      "call_id": "00000000-0000-4000-8000-000000000001",
      "epoch": 1,
      "lease_id": "00000000-0000-4000-8000-000000000002",
      "next_seq": 1,
      "state": "listening"
    }
  }
errors:
  - code: -32005
    type: "chat_has_call"
    when: "The chat has an open call; `data.own` tells whether it is yours and `take_over` works"
  - code: -32005
    type: "voice_limit"
    when: "The user has `voice.max_calls_per_user` open calls"
  - code: -32005
    type: "voice_busy"
    when: "The Engine has `voice.max_calls` open calls"
  - code: -32004
    type: "model_not_found"
    when: "A model is not installed; `data.role` is stt, chat or tts"
  - code: -32005
    type: "unknown_voice"
    when: "The speech model has no such voice"
  - code: -32005
    type: "unsupported_language"
    when: "The recognition model does not declare the language in this script"
  - code: -32005
    type: "script_required"
    when: "The recognition model reads the language in several scripts and `language` names none"
  - code: -32005
    type: "other_model"
    when: "A background job runs with another chat model (`data.model`)"
  - code: -32005
    type: "request_conflict"
    when: "This `request_id` was used for another call"
---

# voice.start

Starts a call on an existing chat: the user speaks, the chat model answers in that chat, and the answer is read aloud. The speech models must be installed on this machine; the chat model is an installed one or a provider's. A chat has one call at a time and a call has one client, named by its `lease_id`.

How a call works from start to end: [voice overview](README.md).

## Endpoint, execution and permissions

| Property | Contract |
|---|---|
| Wire endpoint | `POST /v1/cep`; method `voice.start` |
| Execution | Synchronous: the result is in the JSON-RPC `result` field |
| Required scope | `exec` |
| MCP | Not offered to MCP clients |
| Idempotent | A repeated request is recognised |
| Side effects | Opens a call that lasts until `voice.end`, or until its client sends nothing for `voice.lease_seconds` |

Send a Bearer token when API authentication is on. Authentication failures are HTTP 401; method errors are JSON-RPC error objects, normally with HTTP 200, so check for `error` in the reply. See [the common CEP contract](../../README.md).

## How it works

1. Check that the caller may write to the chat and that an API key reaches `chat`, `sessions` and `audio`
2. Check that the models are installed, that the voice exists and that the recognition model does not exclude the language
3. Check that no background job runs with another installed chat model
4. Check the limits of open calls; with `take_over`, end the caller's own call on this chat
5. Open the call in the state `listening`, and make a greeting ready for the case that nobody speaks ([Speaking first](README.md#speaking-first))

```mermaid
flowchart TD
    C["Client request"] --> A["Authentication, scope and typed params"]
    A --> P0["Check that the caller may write to the chat and that an API key reaches chat, sessions and audio"]
    P0 --> P1["Check that the models are installed, that the voice exists and that the recognition model does not exclude the language"]
    P1 --> P2["Check that no background job runs with another installed chat model"]
    P2 --> P3["Check the limits of open calls; with take_over, end the caller's own call on this chat"]
    P3 --> P4["Open the call in the state listening"]
    P4 --> R["JSON-RPC result or error"]
```

## Parameters, defaults and value effects

| Parameter | Type | Required | Meaning, default and constraints |
|---|---|---|---|
| `project_id` | string \| null | No | The project of that chat, when it has one |
| `request_id` | string | Yes | A new ID for each start. The same request again returns the same call |
| `session_id` | string | Yes | An existing chat the caller may write to |
| `settings` | object | Yes | The models, the voice and the language of the call |
| `settings.approval_mode` | string \| null | No | The approval mode of the jobs this call starts: `full_access`, `sandboxed` or `strict`. It can make the Engine's own mode stricter, never looser |
| `settings.chat` | string | Yes | A chat model: an installed one, or `<provider>/<model>` of a provider in providers.json |
| `settings.greet_after_ms` | integer \| null | No | Milliseconds of silence at the start of the call before the voice speaks first, in one sentence that fits the chat: 200 to 30000, 0 = never. Without it: `voice.greet_after_ms` |
| `settings.language` | string | Yes | The language spoken in the call, such as `hi`, `pt-BR` or `zh-Hant`. `coverage` in the reply tells which region or script the models really use |
| `settings.speed` | number \| null | No | How fast the voice speaks: 0.5 to 2.0, 1.0 is its own pace. Only for a model with `capabilities.speed` in `audio.voices` |
| `settings.spoken_instruction` | string \| null | No | How to answer aloud, for this call only: it is not written to the chat |
| `settings.stt` | string | Yes | An installed speech-to-text model |
| `settings.tts` | string | Yes | An installed text-to-speech model |
| `settings.update_after_ms` | integer \| null | No | Milliseconds nobody talks before the voice says what the running jobs have done meanwhile: 5000 to 600000, 0 = never. Without it: `voice.update_after_ms` |
| `settings.voice` | string | Yes | A voice of that model, from `audio.voices` |
| `take_over` | boolean | No | End your own open call on this chat and start this one: for a client that was reloaded |
| `version` | integer | Yes | The version of the voice protocol: 1 |

Unknown parameters are refused (`-32602`).

## Request examples

Replace IDs and model names with values from your Engine.

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "method": "voice.start",
  "params": {
    "request_id": "begin",
    "session_id": "chat",
    "settings": {
      "chat": "assistant",
      "language": "fr",
      "stt": "recognizer",
      "tts": "speaker",
      "voice": "default"
    },
    "version": 1
  }
}
```

### Language

`language` is compared with the tags the models declare (`audio.languages`, `audio.voices`). `coverage.recognition` and
`coverage.synthesis` tell how well they fit; `recognition_language` and `synthesis_language` are the declared tags the call really uses.

**Several languages.** The recognition writes everything in `language` when that is the only one: Hindi in a call set to `en` then
comes out as English words that were never said. Name the languages the user speaks in `languages`, whatever language the voice has. Each recording is
then heard in the one of these and `language` that it sounds like, and `coverage.recognition_languages` lists them. A client that sends no
`languages` gets those of the setting `voice.languages`.

| Coverage | Meaning | Example: requested, declared |
|---|---|---|
| `Exact` | The same language, script and region | `en-US`, `en-us` |
| `PrimaryOnly` | The model declares the language without the region or script | `en-US`, `en` |
| `Narrower` | The model declares a region the request leaves open | `en`, `en-US` |
| `OtherVariety` | The model declares another region: the call works with that one | `en-AU`, `en-US` |
| `Unknown` | The model declares nothing, or only its tag names a script | `zh`, `zh-Hans` |
| `Unsupported` | Another language or another script. A recognition model is refused; a speech model leaves the answers in text only | `zh-Hant`, `zh-Hans` |

### Take over after a reload

A client that was reloaded has lost its `lease_id`. It takes its call over with a new `request_id`; the old `lease_id` stops working:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "voice.start",
  "params": {
    "version": 1,
    "request_id": "after-reload",
    "session_id": "chat",
    "take_over": true,
    "settings": { "stt": "recognizer", "chat": "assistant", "tts": "speaker", "voice": "default", "language": "fr" }
  }
}
```

## Response and field meanings

```json
{
  "id": 1,
  "jsonrpc": "2.0",
  "result": {
    "call_id": "00000000-0000-4000-8000-000000000001",
    "epoch": 1,
    "lease_id": "00000000-0000-4000-8000-000000000002",
    "next_seq": 1,
    "state": "listening"
  }
}
```

| Field | Meaning |
|---|---|
| `call_id, lease_id` | Sent with every later request. Keep `lease_id` private to this client |
| `state` | `listening` |
| `epoch` | Number of the microphone period; `voice.pause` raises it |
| `next_seq` | Number of the first packet |
| `settings` | The settings in use |
| `coverage` | How well the speech models fit `settings.language`; see [Language](#language). `voice_mode` and `coherent_input` describe the speech model |
| `no_jobs` | Only when no job can start with the installed model of the call: `reason` (`needs_2_slots`) and `message`, for the client to show. With `serving.slots` 2 or more, or a provider's model, it is absent |

## Errors and recovery

| Code / type | When | Recovery |
|---|---|---|
| HTTP 401 | No token or a wrong one while authentication is on | Send the configured token |
| `-32602` / `invalid_params` | A field is missing, unknown or out of range; `data.errors[].path` names it | Fix the request against the Parameters table |
| `-32002` / `forbidden` | The key does not allow this method or one it uses | Use a key with the groups `voice`, `chat`, `sessions` and `audio` |
| `-32004` / `session_not_found` | The chat does not exist or the caller may not write to it | Create a chat with `sessions.create`, or ask its owner |
| `-32005` / `chat_has_call` | The chat has an open call; `data.own` tells whether it is yours and `take_over` works | With `data.own: true`, send the start again with a new `request_id` and `take_over: true`. With `false`, wait for the other member |
| `-32005` / `voice_limit` | The user has `voice.max_calls_per_user` open calls | End a call of this user, or raise `voice.max_calls_per_user` |
| `-32005` / `voice_busy` | The Engine has `voice.max_calls` open calls | Try again later, or raise `voice.max_calls` |
| `-32004` / `model_not_found` | A model is not installed; `data.role` is stt, chat or tts | Install the model or choose one from `models.list` |
| `-32005` / `unknown_voice` | The speech model has no such voice | Choose a voice from `audio.voices` |
| `-32005` / `unsupported_language` | The recognition model does not declare the language in this script | Choose a language from `audio.languages`, or another recognition model |
| `-32005` / `script_required` | The recognition model reads the language in several scripts and `language` names none | Send one of the declared tags with its script, such as `sr-Latn` |
| `-32005` / `other_model` | A background job runs with another installed chat model (`data.model`) | Start the call with the model `data.model`, or wait until the job ends |
| `-32005` / `request_conflict` | This `request_id` was used for another call | Use a new `request_id` |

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

The settings stay the same for the whole call. When the speech model does not declare the language, the call works and answers in text only (`voice.text_only`). The same request with the same `request_id` returns the same call.

- [`voice.input`](voice.input.md)
- [`voice.events`](voice.events.md)
- [`voice.end`](voice.end.md)

## Implementation reference

- [api/src/cep/methods/voice/](../../../../../api/src/cep/methods/voice/)
- [api/src/voice/](../../../../../api/src/voice/README.md)
