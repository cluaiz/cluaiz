---
method: "POST"
path: "/v1/chat/completions"
group: "Chat"
category: "ai-inference"
summary: "Chat with an installed model: text and media in, text out, streamed or whole"
params:
  - name: "messages"
    type: "Array"
    req: true
    default: "-"
    allowed: "Array of message objects"
    desc: "Full dialogue history. Content supports plain text or arrays (`text`, `image_url`, `audio_url`, `input_audio`, `file_url`, `video_url`). `file_url` uses native document text or rendered PDF pages for a selected image-capable package with projector. `video_url` uses packaged decoding to timestamped image frames; optional `video_url.include_audio` defaults to false and requires selected-model audio support. See the media route reference."
  - name: "model"
    type: "String"
    req: false
    default: "\"auto\""
    allowed: "Model ID or `\"auto\"`"
    desc: "Model to use. `\"auto\"` uses the active model loaded in the chat or vision slot. A provider's model, `<provider>/<model>` from providers.json, runs through this chat with the provider generating the answer (see Model providers)."
  - name: "stream"
    type: "Boolean"
    req: false
    default: "false"
    allowed: "`true`, `false`"
    desc: "Whether to stream tokens incrementally via Server-Sent Events (SSE)."
  - name: "stream_options"
    type: "Object"
    req: false
    default: "null"
    allowed: "`{\"include_usage\": true}`"
    desc: "With `stream: true`, `include_usage: true` adds a last chunk with empty `choices` and the `usage` object, as OpenAI does."
  - name: "return_progress"
    type: "Boolean"
    req: false
    default: "false"
    allowed: "`true`, `false`"
    desc: "With `stream:true`, adds separate `event: cluaiz.progress` observations starting before model/source preparation. Completion chunks remain unchanged. Ignored for non-streaming responses."
  - name: "temperature"
    type: "Float"
    req: false
    default: "0.7"
    allowed: "`0.0 - 2.0`"
    desc: "Sampling temperature. Lower values (0.0) force factual logic; higher values increase variety."
  - name: "max_tokens"
    type: "Integer"
    req: false
    default: "until the model ends or the context is full (`2048` with attachments)"
    allowed: "$\\ge 1$"
    desc: "Maximum number of completion tokens to generate. With tool steps the limit is one budget for the whole turn: each step gets only what is left, and when it is spent the turn ends with `finish_reason: \"length\"` and the text so far (since 2026-11-25, run 78). Thinking in the first step is not counted against it yet. Also the room kept free for the answer when the history is fitted; see Context window."
  - name: "max_completion_tokens"
    type: "Integer"
    req: false
    default: "null"
    allowed: "$\\ge 1$"
    desc: "OpenAI's newer name for max_tokens; wins when both are sent (since 2026-11-25, run 78)."
  - name: "think_mode"
    type: "String / Integer"
    req: false
    default: "\"auto\""
    allowed: "`\"auto\"`, `\"off\"`, `\"on\"`, or integer (e.g. `768`)"
    desc: "Controls Chain-of-Thought reasoning token emission and budget."
  - name: "reasoning_effort"
    type: "String"
    req: false
    default: "\"auto\""
    allowed: "`\"low\"`, `\"medium\"`, `\"high\"`, `\"max\"`, `\"auto\"`"
    desc: "OpenAI-compatible alias for reasoning token budget."
  - name: "skip_reasoning"
    type: "Boolean"
    req: false
    default: "false"
    allowed: "`true`, `false`"
    desc: "Bypasses the reasoning monologue phase entirely for lower latency."
  - name: "temporary_chat"
    type: "String"
    req: false
    default: "null"
    allowed: "`\"lite\"`, `\"strict\"`"
    desc: "Private chat: `\"lite\"` keeps nothing on disk (no chat memory, events or ledger); `\"strict\"` also leaves out the project's agent files."
  - name: "session_id"
    type: "String"
    req: false
    default: "null"
    allowed: "String"
    desc: "Session identifier used to preserve conversation tool-call state across multi-turn sessions."
  - name: "top_p"
    type: "Float"
    req: false
    default: "0.95"
    allowed: "`0.0 - 1.0`"
    desc: "Nucleus sampling probability mass threshold."
  - name: "top_k"
    type: "Integer"
    req: false
    default: "40"
    allowed: "$\\ge 1$"
    desc: "Top-k tokens to sample from at each step."
  - name: "min_p"
    type: "Float"
    req: false
    default: "0.05"
    allowed: "`0.0 - 1.0`"
    desc: "Minimum probability threshold relative to the top token."
  - name: "repetition_penalty"
    type: "Float"
    req: false
    default: "1.1"
    allowed: "$\\ge 1.0$"
    desc: "Penalizes repetitive phrases and token loops."
  - name: "presence_penalty"
    type: "Float"
    req: false
    default: "0.0"
    allowed: "$\\ge 0.0$"
    desc: "Penalizes new tokens based on whether they appear in the text so far."
  - name: "frequency_penalty"
    type: "Float"
    req: false
    default: "0.0"
    allowed: "$\\ge 0.0$"
    desc: "Penalizes new tokens based on their frequency in the text so far."
  - name: "stop"
    type: "String or Array"
    req: false
    default: "null"
    allowed: "A string or an array of strings"
    desc: "The answer ends before the first of these strings; the string itself is not sent and `finish_reason` is `stop`. Applies to the answer, not to thinking. Installed and provider models (run 34)."
  - name: "seed"
    type: "Integer"
    req: false
    default: "null"
    allowed: "Integer"
    desc: "Random seed for deterministic, reproducible generation."
  - name: "keep_alive"
    type: "Integer"
    req: false
    default: "null"
    allowed: "Minutes (e.g. `5`, `0`, `-1`)"
    desc: "Positive minutes retain after completion; `0` unloads, omission/`-1` retains. This value is not seconds."
  - name: "response_format"
    type: "Object"
    req: false
    default: "null"
    allowed: "Object"
    desc: "The answer is JSON, held to its shape by a grammar (llama-server's way): `{\"type\": \"json_object\"}` (any object, or the object's `schema`), or `{\"type\": \"json_schema\", \"json_schema\": {\"schema\": {...}}}`. The schema goes into llama.cpp's template call, as llama-server does, so the grammar has the thinking block in it: the model thinks first, then writes JSON; image and audio prompts keep a plain JSON grammar, which waits for the end of thinking only when the template opens the thinking block in the prompt. With the client's `tools` (and `tool_choice` not `none`) the schema is not grammar-enforced, so tool calls still work; llama-server cannot hold both in one grammar either (since 2026-11-25, run 73: one grammar for both let small models write the schema's JSON instead of a call). Without the client's `tools`, the Engine's own functions are left out of the request, so the schema is enforced and thinking is kept. An empty schema means any object. Note: the Engine keeps request JSON in sorted maps, so the properties of a schema come out in alphabetical order; send a `grammar` when the order matters."
  - name: "tools"
    type: "Array"
    req: false
    default: "null"
    allowed: "Array of tool definitions"
    desc: "List of tools the model may call (Function Calling) in the model's own format when its chat template renders tools, else via `<tool_call>` XML (`context_policy: {\"tool_format\": \"inline\"}` always uses the XML; see Native tool calls)."
  - name: "tool_choice"
    type: "String / Object"
    req: false
    default: "\"auto\""
    allowed: "`\"auto\"`, `\"none\"`, `\"required\"`, `{\"type\": \"function\", \"function\": {\"name\": ...}}`"
    desc: "`\"auto\"` (default): the model decides. `\"none\"`: none of the Engine's tools (installed, loaded or suggested); the client's functions stay in the template, but no call is asked for (llama.cpp's NONE). `\"required\"`: the answer must be a call (llama.cpp's strict call grammar, as llama-server). `{\"type\": \"function\", \"function\": {\"name\": \"X\"}}`: only the client's function X is offered and a call is required; the Engine's own functions are left out; X not in `tools`: HTTP 400. llama-server itself reads only the three strings (an object falls back to auto there). Any other value: HTTP 400 naming `tool_choice`. `required` holds for the request's first answer: after the Engine ran one of its own functions, the next step may answer. On an image or audio request the later tool steps drop `tool_choice` too. With `none`, a call the model writes anyway comes back as answer text in `content` (since 2026-11-25)."
  - name: "tool_search"
    type: "Boolean"
    req: false
    default: "true"
    allowed: "`true`, `false`"
    desc: "Suggest installed, switched-on tools that fit the message and let the model load them on demand. `false` leaves suggestions out. See Tools on demand."
  - name: "max_steps"
    type: "Integer"
    req: false
    default: "100"
    allowed: "`0` or more"
    desc: "Most model generations in one turn, counting each round of tool calls. `0` means no limit. Repeating the same tool call with the same arguments (key order and spaces do not matter) is caught either way: the second time the call is not run and the model gets the earlier result back, marked as a repeat; the third time the tool steps end. Counts start again after any call the turn had not made before. When the turn ends at either limit, the model is asked once more with no tools and its reply is returned as the answer (one generation more than `max_steps`); not when the request has its own `tools`, whose calls go back to the client as before. On an image or audio request that last answer offers no tools either. The terminal agent does the same (since 2026-11-25). Any other value is ignored."
  - name: "history"
    type: "String"
    req: false
    default: "\"client\""
    allowed: "`\"client\"`, `\"engine\"`"
    desc: "`client`: the request carries the whole conversation. `engine`: send only the new messages; the Engine puts the chat's logged transcript in front of them (needs `session_id`). See Chat event log."
  - name: "storage"
    type: "String"
    req: false
    default: "\"engine\""
    allowed: "`\"engine\"`, `\"external\"`, `\"none\"`"
    desc: "Where the chat is kept: on disk (`engine`), by the app with the Engine holding it in RAM only and sending `memory_events` with each answer (`external`), or not at all (`none`). See Chat History → storage."
  - name: "history_mode"
    type: "String"
    req: false
    default: "\"recent\""
    allowed: "`\"recent\"`, `\"adaptive\"`, `\"none\"`"
    desc: "`recent`: the whole history; when it does not fit, the Engine first compacts the chat, then drops the oldest turns. `adaptive`: the newest `recent_turns_min` turns in full; older messages come back through recall when they fit the message. `none`: only the system prompt and the current message (plus recall)."
  - name: "context_policy"
    type: "Object"
    req: false
    default: "settings"
    allowed: "see context runtime → Policy"
    desc: "Planner fields for this request only, e.g. `{\"recent_turns_min\": 3}`. Unknown fields and invalid values are ignored."
  - name: "kv_reuse"
    type: "String"
    req: false
    default: "auto"
    allowed: "`\"prefix\"`, `\"chunk\"`"
    desc: "How the KV cache is matched to the new prompt. `prefix`: only the common prefix is kept. `chunk`: shared chunks after it are moved too (llama-server `--cache-reuse`), which keeps the context they were computed with. Auto: `chunk` only when the Engine dropped old turns to fit, otherwise `prefix`, so an edit such as unloading a tool is computed again from the change."
  - name: "grammar"
    type: "String"
    req: false
    default: "null"
    allowed: "GBNF string"
    desc: "llama.cpp GBNF grammar the answer must follow; takes precedence over `response_format`. A grammar llama.cpp cannot parse is logged and the answer is not constrained. It waits for the end of thinking only when the chat template opens the thinking block in the prompt (Qwen3.5); a model that writes the start tag itself (Qwen3) cannot think under a grammar, as in llama-server, which applies a user grammar as given. With the client's `tools` (and `tool_choice` not `\"none\"`) the request is refused with HTTP 400 \"Cannot use custom grammar constraints with tools.\", as llama-server; without client tools the Engine's own functions are left out of that request so the grammar applies (logged). As in llama-server, the sampler picks a token first and the grammar checks only that token; only a rejected token makes the grammar go over the whole vocabulary, so a grammar costs almost no speed (Gemma 4: 14.6 tokens/s with a grammar, 7.5 before this). The same holds for `response_format`; the grammar of native tool calls still masks every candidate, as before."
  - name: "chat_template_kwargs"
    type: "Object"
    req: false
    default: "null"
    allowed: "Object"
    desc: "Additional keyword arguments passed directly to the Jinja chat tokenizer template."
  - name: "logit_bias"
    type: "Object"
    req: false
    default: "null"
    allowed: "Map of token ID to bias"
    desc: "OpenAI's token bias: keys are token ids as strings, values from -100 (the token is never picked) to 100 (it is always picked), for example `{\"57590\": -100}`. On an installed GGUF model llama.cpp's logit-bias sampler adds each value to that token's score before the other samplers. The ids belong to the model's own tokenizer, and one word can have several ids (with and without a leading space). A key that is not a token id, an id past the model's vocabulary, a value outside -100..100, or a non-empty map on a non-GGUF model returns HTTP 400 with `param: \"logit_bias\"`. `{}` means no bias. Provider models get the map unchanged."
  - name: "approval_mode"
    type: "String"
    req: false
    default: "null"
    allowed: "`full_access`, `sandboxed`, `strict`"
    desc: "This request's tool approval mode, for a mode picked in one chat: `full_access`, `sandboxed` or `strict` (the same ids and rules as the global `agent_security_mode`, listed by CEP `config.get`). The request runs in the stricter of this value and the global mode, so a chat can ask more often than the global setting but never less: `strict` in a chat while the global mode is `full_access` asks before every tool call of that request (and every flow), while `full_access` under a global `sandboxed` stays `sandboxed`. It applies to this request only: nothing is saved, the global setting is not changed, and other chats and callers are not affected, so send it with every message of the chat. Missing or `null` = the global mode. A value that is not one of the three ids returns HTTP 400 with `param: \"approval_mode\"`."
request_payload: |
  {
    "model": "llama_3.2_instruct-3b-gguf-q4_k_m",
    "messages": [
      {
        "role": "user",
        "content": "Say hello in one word."
      }
    ],
    "max_tokens": 8,
    "temperature": 0
  }
response: |
  {
    "choices": [
      {
        "finish_reason": "stop",
        "index": 0,
        "message": {
          "content": "Hello",
          "role": "assistant"
        }
      }
    ],
    "created": 1792975420,
    "engine": {
      "context": {
        "prompt_tokens": 16,
        "processed_tokens": 16,
        "cache_n": 0,
        "n_ctx": 6912,
        "stop": "eos"
      },
      "load": {
        "placement": "Hybrid",
        "n_gpu_layers": 11,
        "n_ctx": 6912,
        "cache_type": "kv8"
      },
      "timings": {
        "predicted_n": 1
      }
    },
    "id": "chatcmpl-315047ab1f6e41d787ff2b2a61fa0dec",
    "model": "llama_3.2_instruct-3b-gguf-q4_k_m",
    "object": "chat.completion",
    "context_report": {
      "plan": {
        "n_ctx": 6912,
        "available_tokens": 6760,
        "history_mode": "recent",
        "needs_compaction": false
      },
      "tools": {},
      "timing": {}
    }
  }
streaming: "`stream: true`: Server-Sent Events, OpenAI `chat.completion.chunk` deltas, then `[DONE]`; with `return_progress: true`, named `cluaiz.progress` events too"
errors:
  - status: 400
    type: "invalid_request_error"
    when: "`messages` is empty, a field is invalid, or the model is not installed (`code: model_not_found`)"
  - status: 400
    type: "exceed_context_size_error"
    when: "The request does not fit the context and context shifting is off"
  - status: 401
    type: "unauthenticated"
    when: "API authentication is on and no valid token was sent"
  - status: 413
    type: "request_too_large"
    when: "The body (with inline media) is over the attachment limit"
  - status: 429
    type: "rate_limit_error"
    when: "The loaded model is busy (`code: busy`): its queue is full (`serving.max_queued`, `serving.per_org_max_queued`) or the turn waited `serving.queue_timeout_seconds`; the `Retry-After` header says when to retry"
  - status: 503
    type: "resource_error"
    when: "Earlier attachment requests kept the media pipeline busy for 120 seconds (`code: media_busy`); retry later"
  - status: 503
    type: "engine_load_error"
    when: "No placement of the model fits the free memory (`code: insufficient_memory`); the message says how much is missing. Free memory, lower the context, or use a smaller quantization"
  - status: 500
    type: "engine_load_error"
    when: "llama.cpp could not load the model for another reason"
---

# Chat & Multimodal Completions API

`POST /v1/chat/completions`

Generates conversational completions, structured outputs, tool/function calling, and model-supported image/audio/video answers, with optional token streaming. Document attachments use shared extraction; PDFs use page images when the selected package declares image input and includes a projector.

## Select a model for the request

Read `models.list` and use an exact `models[].id`. The API Explorer Model dropdown writes that value into the JSON `model`. Its choices follow declared tasks and the payload's media parts; the engine still validates the actual model/projector assets.

| Request content | Selected model / assets |
|:---|:---|
| Text string or `text` parts | Compatible chat/text-generation model |
| `image_url` | Vision-capable chat model with a matching vision projector |
| `audio_url` or `input_audio` | Audio-capable chat model with its matching audio projector; not a TTS model |
| `video_url`, `include_audio:false` | Vision model/projector; sampled frames become timestamped visual context |
| `video_url`, `include_audio:true` | Both visual and audio capabilities/assets |
| `file_url` | PDF pages go to the selected image-capable package with a projector; otherwise shared native extraction/OCR supplies text. DOC/DOCX/code/text use native text extraction. |

`model:"auto"` uses the configured active chat/vision slot. It does not promise to discover a model that supports every supplied attachment. Choose an explicit compatible ID when testing media. An ONNX image embedding model returns vectors through `/v1/embeddings`; it is not a vision chat model. Native `/v1/ingest` extracts text without selecting a model.

The content fragments later in this page belong inside `messages`. A complete request looks like this (replace the model ID with your installed vision package):

```json
{
  "model": "gemma-4-e4b-it-gguf-Q4_K_M",
  "messages": [{"role":"user","content":[
    {"type":"text","text":"Describe this image."},
    {"type":"image_url","image_url":{"url":"https://example.com/diagram.png"}}
  ]}],
  "stream": false,
  "max_tokens": 128,
  "keep_alive": 0
}
```

Use a URL serving a real image, an authorized server-local path, or a real data URI. A browser-local filename alone does not upload its bytes. Multiple parts keep their message order; do not nest an embeddings-style `{type:"image",source:...}` inside chat.


### A provider's model

A model named `<provider>/<model>`, such as `myapi/model-name`, belongs to a provider in providers.json ([Model providers](../../engine/providers.md)). It runs through this same chat: memory, `session_id`, Engine tools, context planning, attachments and `chat.cancel` work as for an installed model, and the provider generates the answer. Load settings (`llama`, `keep_alive`), `top_k`, `min_p`, `repetition_penalty` and `grammar` do not apply to it; `chat.skip_reasoning` answers `reasoning_unavailable`. Errors from the provider have `type: "provider_error"`. `/v1/models` lists these models with `provider` and `context_window`.

## Request flow

![One chat request: preflight (model, memory, project files, tools, context plan), dispatch, the agent turn, the approval gate for each tool call, then the answer](../../assets/api/chat-pipeline.png)

```mermaid
flowchart LR
    C["POST /v1/chat/completions: messages"] --> A["Auth and request validation"]
    A --> P["Shared attachment preparation: text, pages, images, audio or video samples"]
    P --> H["Selected chat model, context planning and admission"]
    H --> T["Generation and permitted tool loop"]
    T --> J["stream false: one chat completion JSON"]
    T --> S["stream true: SSE deltas and completion"]
```

## Many requests at once

The loaded model answers as many chat turns at once as `serving.slots` (default 1; an agent the model runs
with `agent_run` is part of its turn). Turns that arrive meanwhile wait in a queue per organisation (the organisation of the
request's `session_id`); the next turn is taken from the organisations in turn, first come first served
inside one, so a single request of one organisation waits at most one turn behind another
organisation's many. A turn that cannot wait gets HTTP 429 with `code: "busy"` and `Retry-After`:

| Setting (`config.set` section `serving`) | Default | What it does |
|---|---|---|
| `max_queued` | `64` | Turns that may wait at once |
| `per_org_max_queued` | `16` | Turns of one organisation that may wait at once (0: no own limit) |
| `queue_timeout_seconds` | `60` | Longest wait before `busy` |
| `slots` | `1` | Turns answered at once on the loaded model (llama-server `--parallel`): each gets its own KV sequence and they share one decode per step; 1 to 256, read when a model loads. With more than 1, image and audio requests run alone between them and a session's saved KV is not used |
| `ctx_per_slot` | `0` | Context tokens of each slot; 0: the slots share the planned context; read when a model loads |
| `isolate_models` | `false` | The chat model runs in a process of its own: a crash of llama.cpp or the graphics driver ends the requests on that model with an error (with `slots` above 1 all that run at once), and the server goes on; the next request loads the model again. Read when a model loads |
| `crash_limit` | `3` | Crashes of one model in a row, without a finished answer between them, after which it waits (0: no limit) |
| `crash_pause_seconds` | `60` | How long it waits; requests for it get an error that says so |
| `max_unread_bytes` | `1048576` | Text of one streamed answer that may wait for a client that reads slower than the model writes. Beyond it only that request ends: the client still gets the text up to there, then one error. 0: no limit |

A provider's model (`<provider>/<model>`) does not queue: it does not use the local model.

## Endpoint Information

* **HTTP Method:** `POST`
* **Path:** `/v1/chat/completions`
* **Content-Type:** `application/json`
* **Authentication:** `Authorization: Bearer <session-token>` when API authentication is required
* **Streaming Protocol:** Server-Sent Events (SSE) via `text/event-stream` (when `stream: true`)


## Request Parameters

| Parameter | Type | Required | Default | Allowed Values / Range | Description |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`messages`** | Array | **Yes** | - | Array of message objects | Full dialogue history. Content supports plain text or arrays (`text`, `image_url`, `audio_url`, `input_audio`, `file_url`, `video_url`). `file_url` uses native document text or rendered PDF pages for a selected image-capable package with projector. `video_url` uses packaged decoding to timestamped image frames; optional `video_url.include_audio` defaults to false and requires selected-model audio support. See the [media route reference](../README.md). |
| **`model`** | String | No | `"auto"` | Model ID or `"auto"` | Model to use. `"auto"` uses the active model loaded in the chat or vision slot. |
| **`stream`** | Boolean | No | `false` | `true`, `false` | Whether to stream tokens incrementally via Server-Sent Events (SSE). |
| **`stream_options`** | Object | No | - | `{"include_usage": true}` | With `stream: true`, `include_usage: true` adds a last chunk with empty `choices` and the `usage` object (as OpenAI does). The owner's stream telemetry setting also turns this chunk on and adds the context breakdown to it. Every other chunk has one choice; a chunk that carries only an Engine report has an empty `delta`, so a loop that reads `choices[0]` works unchanged. |
| **`return_progress`** | Boolean | No | `false` | `true`, `false` | With `stream:true`, adds separate `event: cluaiz.progress` observations starting before model/source preparation. Completion chunks remain unchanged. Ignored for non-streaming responses. |
| **`temperature`** | Float | No | `0.7` | `0.0 - 2.0` | Sampling temperature. Lower values (0.0) force factual logic; higher values increase variety. |
| **`max_completion_tokens`** | Integer | No | - | $\ge 1$ | OpenAI's newer name for `max_tokens`; wins when both are sent, as OpenAI treats `max_tokens` as deprecated (since 2026-11-25, run 78; before, `max_tokens` won). |
| **`max_tokens`** | Integer | No | until the model ends or the context is full (`2048` with attachments) | $\ge 1$ | Maximum number of answer tokens to generate. With tool steps the limit is one budget for the whole turn: each step gets only what is left, and when it is spent the turn ends with `finish_reason: "length"` and the text so far (since 2026-11-25, run 78). Thinking in the first step is not counted against it yet. Thinking is limited separately by `reasoning_effort`, so with a thinking model `usage.completion_tokens` (answer plus thinking) can be larger than `max_tokens`. Also the room kept free for the answer when the history is fitted; see [Context window](#context-window--context-shifting). |
| **`think_mode`** | String / Integer | No | `"auto"` | `"auto"`, `"off"`, `"on"`, or integer (e.g. `768`) | Controls Chain-of-Thought reasoning token emission and budget. |
| **`reasoning_effort`** | String or Integer | No | `"auto"` | `"low"`, `"medium"`, `"high"`, `"max"`, `"auto"`, or a number of thinking tokens | Thinking budget; see [Reasoning Budget Levels](#reasoning-budget-levels-think_mode--reasoning_effort). |
| **`skip_reasoning`** | Boolean | No | `false` | `true`, `false` | Bypasses the reasoning monologue phase entirely for lower latency. |
| **`temporary_chat`** | String | No | `null` | `"lite"`, `"strict"` | Private chat: `"lite"` keeps nothing on disk (no chat memory, events or ledger); `"strict"` also leaves out the project's agent files. |
| **`session_id`** | String | No | `null` | String | Session identifier used to preserve conversation tool-call state across multi-turn sessions. |
| **`top_p`** | Float | No | `0.95` | `0.0 - 1.0` | Nucleus sampling probability mass threshold. |
| **`top_k`** | Integer | No | `40` | $\ge 1$ | Top-k tokens to sample from at each step. |
| **`min_p`** | Float | No | `0.05` | `0.0 - 1.0` | Minimum probability threshold relative to the top token. |
| **`repetition_penalty`** | Float | No | `1.1` | $\ge 1.0$ | Penalizes repetitive phrases and token loops. |
| **`presence_penalty`** | Float | No | `0.0` | $\ge 0.0$ | Penalizes new tokens based on whether they appear in the text so far. |
| **`frequency_penalty`** | Float | No | `0.0` | $\ge 0.0$ | Penalizes new tokens based on their frequency in the text so far. |
| **`stop`** | String or Array | No | `null` | String or array of strings | A string or an array of strings; the answer ends before the first match, also when streaming, with `finish_reason: "stop"` (run 34). |
| **`seed`** | Integer | No | `null` | Integer | Random seed for deterministic, reproducible generation. |
| **`keep_alive`** | Integer or String | No | `null` | Minutes (e.g. `5`, `0`, `-1`), or `"30s"`, `"5m"`, `"1h"` | Positive minutes retain after completion; `0` unloads, omission/`-1` retains. A number is minutes, not seconds. A string may carry Ollama's units: `"30s"`, `"5m"`, `"1h"` (seconds round up to whole minutes). Run 35. |
| **`response_format`** | Object | No | `null` | Object | The answer is JSON, held to its shape by a grammar (llama-server's way): `{"type": "json_object"}` (any object, or the object's `schema`), or `{"type": "json_schema", "json_schema": {"schema": {...}}}`. The schema goes into llama.cpp's template call, as llama-server does, so the grammar has the thinking block in it: the model thinks first, then writes JSON; image and audio prompts keep a plain JSON grammar, which waits for the end of thinking only when the template opens the thinking block in the prompt. With the client's `tools` (and `tool_choice` not `none`) the schema is not grammar-enforced, so tool calls still work; llama-server cannot hold both in one grammar either (since 2026-11-25, run 73: one grammar for both let small models write the schema's JSON instead of a call). Without the client's `tools`, the Engine's own functions are left out of the request, so the schema is enforced and thinking is kept. An empty schema means any object. Note: the Engine keeps request JSON in sorted maps, so the properties of a schema come out in alphabetical order; send a `grammar` when the order matters. |
| **`tools`** | Array | No | `null` | Array of tool definitions | List of tools the model may call (Function Calling) in the model's own format when its chat template renders tools, else via `<tool_call>` XML (`context_policy: {"tool_format": "inline"}` always uses the XML; see [Native tool calls](../cep/ai-inference/context/README.md#native-tool-calls)). |
| **`tool_choice`** | String / Object | No | `"auto"` | `"auto"`, `"none"`, `"required"`, `{"type": "function", "function": {"name": ...}}` | `"auto"` (default): the model decides. `"none"`: none of the Engine's tools (installed, loaded or suggested); the client's functions stay in the template, but no call is asked for (llama.cpp's NONE). `"required"`: the answer must be a call (llama.cpp's strict call grammar, as llama-server). `{"type": "function", "function": {"name": "X"}}`: only the client's function X is offered and a call is required; the Engine's own functions are left out; X not in `tools`: HTTP 400. llama-server itself reads only the three strings (an object falls back to auto there). Any other value: HTTP 400 naming `tool_choice`. `required` holds for the request's first answer: after the Engine ran one of its own functions, the next step may answer. On an image or audio request the later tool steps drop `tool_choice` too. With `none`, a call the model writes anyway comes back as answer text in `content` (since 2026-11-25). |
| **`tool_search`** | Boolean | No | `true` | `true`, `false` | Suggest installed, switched-on tools that fit the message and let the model load them on demand. `false` leaves suggestions out. See [Tools on demand](#tools-on-demand). |
| **`max_steps`** | Integer | No | `100` | `0` or more | Most model generations in one turn, counting each round of tool calls. `0` means no limit. Repeating the same tool call with the same arguments (key order and spaces do not matter) is caught either way: the second time the call is not run and the model gets the earlier result back, marked as a repeat; the third time the tool steps end. Counts start again after any call the turn had not made before. When the turn ends at either limit, the model is asked once more with no tools and its reply is returned as the answer (one generation more than `max_steps`); not when the request has its own `tools`, whose calls go back to the client as before. On an image or audio request that last answer offers no tools either. The terminal agent does the same (since 2026-11-25). Any other value is ignored. |
| **`history`** | String | No | `"client"` | `"client"`, `"engine"` | `client`: the request carries the whole conversation. `engine`: send only the new messages; the Engine puts the chat's logged transcript in front of them (needs `session_id`). See [Chat event log](#chat-event-log). |
| **`storage`** | String | No | `"engine"` | `"engine"`, `"external"`, `"none"` | Where the chat is kept: on disk (`engine`), by the app with the Engine holding it in RAM only and sending `memory_events` with each answer (`external`), or not at all (`none`). See [Chat History → storage](../cep/ai-inference/sessions/README.md#where-a-session-is-kept-storage). |
| **`user`** | String | No | - | at most 128 characters | The app's end user (OpenAI's `user`). Notes the model keeps in this chat belong to that user, and only that user's notes reach the model; one Engine can serve many users of an app without their memories mixing. Without it: the Engine's own user. |
| **`history_mode`** | String | No | `"recent"` | `"recent"`, `"adaptive"`, `"none"` | `recent`: the whole history; when it does not fit, the Engine first compacts the chat, then drops the oldest turns. `adaptive`: the newest `recent_turns_min` turns in full; older messages come back through [recall](#recall) when they fit the message. `none`: only the system prompt and the current message (plus recall). |
| **`context_policy`** | Object | No | settings | see [context runtime → Policy](../cep/ai-inference/context/README.md#policy) | Planner fields for this request only, e.g. `{"recent_turns_min": 3}`. Unknown fields and invalid values are ignored. |
| **`kv_reuse`** | String | No | auto | `"prefix"`, `"chunk"` | How the KV cache is matched to the new prompt. `prefix`: only the common prefix is kept. `chunk`: shared chunks after it are moved too (llama-server `--cache-reuse`), which keeps the context they were computed with. Auto: `chunk` only when the Engine dropped old turns to fit, otherwise `prefix`, so an edit such as unloading a tool is computed again from the change. |
| **`grammar`** | String | No | `null` | GBNF string | llama.cpp GBNF grammar the answer must follow; takes precedence over `response_format`. A grammar llama.cpp cannot parse is logged and the answer is not constrained. It waits for the end of thinking only when the chat template opens the thinking block in the prompt (Qwen3.5); a model that writes the start tag itself (Qwen3) cannot think under a grammar, as in llama-server, which applies a user grammar as given. As in llama-server, the sampler picks a token first and the grammar checks only that token; only a rejected token makes the grammar go over the whole vocabulary, so a grammar costs almost no speed (Gemma 4: 14.6 tokens/s with a grammar, 7.5 before this). The same holds for `response_format`; the grammar of native tool calls still masks every candidate, as before. |
| **`chat_template_kwargs`** | Object | No | `null` | Object | Additional keyword arguments passed directly to the Jinja chat tokenizer template. |
| **`logit_bias`** | Object | No | `null` | Map of token ID to bias | OpenAI's token bias: keys are token ids as strings, values from -100 (the token is never picked) to 100 (it is always picked), for example `{"57590": -100}`. On an installed GGUF model llama.cpp's logit-bias sampler adds each value to that token's score before the other samplers. The ids belong to the model's own tokenizer, and one word can have several ids (with and without a leading space). A key that is not a token id, an id past the model's vocabulary, a value outside -100..100, or a non-empty map on a non-GGUF model returns HTTP 400 with `param: "logit_bias"`. `{}` means no bias. Provider models get the map unchanged. |
| **`approval_mode`** | String | No | `null` | `full_access`, `sandboxed`, `strict` | This request's tool approval mode, for a mode picked in one chat: `full_access`, `sandboxed` or `strict` (the same ids and rules as the global `agent_security_mode`, listed by CEP `config.get`). The request runs in the stricter of this value and the global mode, so a chat can ask more often than the global setting but never less: `strict` in a chat while the global mode is `full_access` asks before every tool call of that request (and every flow), while `full_access` under a global `sandboxed` stays `sandboxed`. It applies to this request only: nothing is saved, the global setting is not changed, and other chats and callers are not affected, so send it with every message of the chat. Missing or `null` = the global mode. A value that is not one of the three ids returns HTTP 400 with `param: "approval_mode"`. |

> [!NOTE]
> **BitNet (1-bit / 1.58-bit) Models**:
> 1-bit and ternary quantized architectures operate natively with greedy argmax decoding for deterministic mathematical stability. For BitNet models, `temperature`, `top_p`, `top_k`, and `min_p` overrides are safely bypassed while penalty samplers remain active.


## Attachment processing events

Add `"return_progress":true` to the existing streaming chat request. Authorization remains required. Existing clients that omit this option receive their previous SSE contract.

Chat attachment preparation is bounded to one request per engine host. While another chat attachment request still owns preparation/generation buffers, a new attachment request waits in line (arrival order) before model loading/source decoding and runs next. Only after waiting 120 seconds does it return `error.type:"resource_error"`, `error.code:"media_busy"`; a cancellation may still be stopping the earlier native worker. Non-streaming requests return HTTP 503; streaming requests use the existing SSE error followed by `[DONE]` (and terminal progress when opted in). Plain text requests bypass this admission. This bound does not certify free RAM, accelerate image encoding or coordinate separate ONNX tasks.

```text
event: cluaiz.progress
data: {"id":"<same chat completion ID>","object":"cluaiz.processing","processing":{"stage":"encoding","state":"running","elapsed_ms":1234,"attachment":{"message_index":0,"part_index":1}}}
```

The numbers above illustrate the schema; they are not a benchmark. `elapsed_ms` is measured since request observation began, including preflight. `attachment` points to the original uploaded content part with zero-based indices, even when an internal system instruction is inserted. A sampled video image adds `frame_index` for that part's decoded frame. Paths, filenames and file contents are not included in progress events.

| Field | Contract |
|---|---|
| `stage` | Observed `queued`, `model_loading`, `reading`, `decoding`, `projector_loading`, `encoding`, `prefill`, `generation`, or terminal `request`. |
| `state` | `running`, `completed`, `reused`, `failed`, or `cancelled`. `projector_loading/reused` means the existing encoder owner was retained. |
| `work` | Optional `{ "completed":N, "total":M, "unit":"tokens" }` from successful native prefill chunks/batches, or `unit:"slices"` from completed native encoding slices for that attachment. These are different operations and must not be combined into a whole-request percentage. |
| Missing `work` | The operation exposes a stage boundary without a reliable fraction. Show an indeterminate animation and elapsed time. No encoder graph percentage or finish-time estimate is fabricated. |

An attachment may produce multiple native slices. Its encoding stage completes only after its final slice, and prefill uses the pinned native helper's own positions, batching and attention behavior. Generation follows successful full prefill. Read/decode observations apply to shared image/audio/document/video preparation; native encoding/prefill observations are wired to GGUF chat. ONNX inference SSE still has its existing task contract and has not gained these events.

The transport uses a bounded observation queue. Slow readers may miss intermediate stages; inference never waits for this queue. The terminal `request` status is retained separately and sent once before `[DONE]`. Normal answer deltas, error objects, reasoning, tool continuations and cancellation remain on their existing paths. HTTP keep-alive comments indicate connection liveness, not processing progress. Dropping the stream signals cancellation; interruption is observed at operation boundaries, with no hard real-time abort guarantee for a long native encode/load.

Early `usage.context_telemetry` remains a text estimate. For attachment requests, `context_telemetry_scope` identifies that it excludes media. Use native prefill `work` for actual processed input-token counts; neither text percentages nor prefill counts represent remaining RAM or upload capacity. The first SSE event is not the first generated answer token.

After projector loading, the incremental request-RAM check returns an error containing `required_bytes`, `workspace_bytes`, `additional_buffer_bytes`, `free_bytes`, `reserve_bytes` and `usable_bytes`. Cold projector admission separately reports its estimated host cost and usable RAM budget. These checks use the existing safety reserve and prepared geometry/copy estimates. Configured byte ceilings are limits, not automatic per-request allocation charges. Workspace is still a conservative configured estimate rather than a measured encoder peak. Under RAM pressure an idle projector can be dropped before a fresh admission attempt; Chat model placement, context, KV settings and SSD policy are unchanged.


## Security Notice: Local File Paths

> [!WARNING]
> Local paths refer to the engine host. A standard route runs as the authenticated owner; the path is canonicalized before it is read. Allowed remote sources and inline bytes use shared source/decoded limits. Always use the actual configured engine address and authentication settings.


## Reasoning Budget Levels (`think_mode` & `reasoning_effort`)

![reasoning_effort as a share of the room: low 25% (at most 2,048 tokens), medium 50% (at most 8,192), high 75% (at most 32,768), max the whole room; auto is 3 minutes of thinking at the model's measured speed, from 1,024 tokens up to high](../../assets/api/thinking-budget.png)

The thinking budget is a share of the *room*: the context left after the prompt, minus the tokens kept
for the answer (`max_tokens`), so the answer always fits. The shares are user settings
(`settings.json` → `optimization.thinking_presets`); the defaults are in `engine/core/src/settings.rs`
(`ThinkingPresets`).

| Effort | Thinking budget (defaults) |
|:---|:---|
| **`"auto"`** | What the machine can think in 3 minutes: the model's measured decode speed times 180 seconds, at least 1,024 tokens and at most `"high"`; never `"max"`. Before the model's first answer (no speed yet) it is `"high"`. |
| **`"low"`** | 25% of the room, at most 2,048 tokens |
| **`"medium"`** | 50% of the room, at most 8,192 tokens |
| **`"high"`** | 75% of the room, at most 32,768 tokens |
| **`"max"`** | The whole room |
| **Number** (e.g. `256`) | That many tokens, never more than the room; `0` answers without thinking |
| `think_mode: "off"` | No thinking (the template's empty thinking block is prefilled) |

Every budget is a ceiling, not a target: a thinking model ends its thinking by itself, so an easy
question uses far less. Auto follows the same idea as llama.cpp's unlimited default, Gemini's dynamic
thinking and Claude's adaptive thinking (the model decides), and adds a cap that keeps a slow machine
from thinking for an hour. Examples: 5 tokens per second gives 1,024 tokens; 36 gives 6,480; 80 gives
14,400; a fast GPU reaches the `"high"` limit. The server log names the number
(`Auto thinking ceiling ... tokens`). For a cloud provider, `"auto"` sends no effort and the provider
decides.

When the budget runs out, the Engine closes the thinking block gently, the way model makers describe it:

![When the thinking budget runs out: finish the line (up to a quarter of the budget, at most 500 tokens), write the wrap-up sentence, then the end tag](../../assets/api/thinking-close.png)


1. **At the end of a line.** With `auto`, `low`, `medium` or `high`, a model in the middle of a line may
   finish it first: up to a quarter of the budget more, at most 500 tokens, never past the room (NVIDIA's
   Nemotron budget control also ends at the next newline). A number and `max` close exactly at the budget.
2. **With a wrap-up sentence.** Before the end-of-thinking tag the Engine writes Qwen's early-stopping
   text: "Considering the limited time by the user, I have to give the solution based on the thinking
   directly now." The model then answers from what it has thought. `reasoning_budget_message` (request
   or settings) replaces the text; the managed prompt `chat.thinking_close` changes the default.

Recorded (run 31, Qwen3-0.6B, `low` = 2,048): two long thoughts closed at 2,069 and 2,124 tokens at a
line end, each followed by a full answer.

### Token Usage Telemetry
Every non-streaming answer has a `usage` object, as OpenAI's does. A streamed answer has it in the last chunk when `stream_options.include_usage` is `true` or stream telemetry is on. Both paths build it the same way: `prompt_tokens` is the engine's count of the last generation's prompt, `completion_tokens` counts every token the model generated in the turn (tool-call steps included), and `completion_tokens_details.reasoning_tokens` the ones inside thinking. It also carries `time_to_first_token_ms`, `total_time_ms`, `model_load_ms` and `tokens_per_second`; `context_telemetry` and `model_header_info` are added only with stream telemetry on:
```json
{
"usage": {
  "prompt_tokens": 42,
  "completion_tokens": 380,
  "total_tokens": 422,
  "prompt_tokens_details": {
    "cached_tokens": 30
  },
  "completion_tokens_details": {
    "reasoning_tokens": 128
  }
}
}
```

`prompt_tokens_details.cached_tokens` is the part of `prompt_tokens` served from a cache when the last generation ran: for an installed model, the prompt tokens reused from its KV cache (not computed again); for a cloud provider, the tokens it read from its prompt cache, as the provider counted them (`0` when it does not say). Cloud providers price cached tokens lower. For Claude the Engine marks the system prompt, the tools and the conversation with `cache_control` (setting `compat.prompt_cache`, see [providers](../../engine/providers.md)); OpenAI, Gemini, Groq, OpenRouter and DeepSeek cache a repeated request start on their own.

When the last generation in the turn drafts tokens using multi-token prediction (MTP), `usage.mtp`
carries `drafted` (guess count), `accepted` (guesses the target kept), and `stopped` (whether Auto's
per-answer speed guard stopped drafting). The speed guard adds `plain_tps` and `drafting_tps` when it
measured those speeds. The object is optional and is available in both usage responses independently
of the stream telemetry setting. In a turn with tool calls, its counts cover the last generation.
The standard token totals count generated tokens as before. In the App's API Explorer, the
**JSON / Raw** response shows the field in the response body or final usage event. Request that
event with `"stream_options": {"include_usage": true}` when using streaming.


## Context Window & Context Shifting

The engine fits every request into the loaded model's context (`n_ctx`), counting with the model's own tokenizer. The `context_shifting` setting (`settings.json` → `optimization`) decides what happens when a conversation outgrows it:

| Setting | Before the request (history too long) | While answering (context full) |
| :--- | :--- | :--- |
| **`Off`** | Error `exceed_context_size_error` (HTTP 400): *request (N tokens) exceeds the available context size (M tokens)*, llama-server's default. | Stops; `finish_reason: "length"`. |
| **`Auto`** (default) | Replaces the long tool results of earlier turns by a short note, then drops the oldest whole turns, until the prompt plus the answer's room fit. Only the overflow when the model's KV cache can shift, else a quarter of the context so the next turns reuse the cache. A model that thinks gets twice the room when the system message, the tools and the current request leave it; earlier turns are not given up for room that dropping them cannot make. | Stops with `"length"`, unless the request asked for more `max_tokens` than the room left: then llama.cpp's context shift (half of the old tokens after BOS) and the answer continues. |
| **`Minimal` / `Standard` / `Aggressive` / `Extreme`** | Same, freeing at least 5 / 10 / 25 / 50% of the context each time. | Same; each shift frees that share. |

Rules that hold in every mode:
- The system message and the newest message are never dropped. A user turn goes with its answer, and a tool result with its call.
- The answer's room is `max_tokens` (at most a quarter of the context, 256–2048 tokens), doubled for a model that thinks first.
- The KV cache is reused: the common prefix, then, as llama-server's `--cache-reuse 256`, shared chunks of at least 256 tokens after it, such as the history left once old turns were dropped. Models whose memory cannot shift (sliding-window or recurrent caches, multimodal prompts) skip the chunk reuse and context shift, as llama-server does; a sliding-window cache that no longer holds the positions a prefix needs is processed again.
- If the newest message alone does not fit, the request fails with `exceed_context_size_error` in every mode.

What happened is reported in the closing `engine.context` object (and `usage.prompt_tokens` uses its count):

```json
{
"context": {
  "n_ctx": 6144,
  "prompt_tokens": 4120,
  "cache_n": 3980,
  "dropped_messages": 2,
  "dropped_tokens": 2096,
  "shifted_tokens": 0,
  "n_tokens": 5302,
  "truncated": true,
  "stop": "eos",
  "kv_reuse": "chunk",
  "reused_chunk_tokens": 3975,
  "processed_tokens": 140,
  "cause": "history_drop",
  "edit_at": null
}
}
```

`cache_n` = prompt tokens reused from the KV cache (`reused_chunk_tokens` of them by moving shared chunks, `kv_reuse: "chunk"`); `processed_tokens` = prompt tokens computed for this request, and `cause` says why: `cold` (nothing cached), `append` (the prompt continues the cache), `edit` (the prompt differs inside the cache from position `edit_at`, e.g. after an unload or a compaction), `history_drop` (old turns dropped to fit), `shift` (a tool-step continuation shifted the context), `restart` (sliding-window or recurrent memory could not be cut at the change) or `media`; `truncated` = the context cut the history or the answer (llama-server's field); `stop` = `eos`, `limit` (max_tokens or the context; `finish_reason: "length"`), `cancel` or `error`.


## Context plan and compaction

Every response carries `context_report.plan`: how the context is shared, in the loaded model's tokens.

```json
{"plan": {
  "history_mode": "recent",
  "n_ctx": 4096,
  "reserve": { "answer": 600, "thinking": 600, "margin": 81 },
  "protected_tokens": 329,
  "available_tokens": 2486,
  "used_tokens": 1793,
  "messages_over_budget": 0,
  "needs_compaction": false,
  "compaction": null
}}
```

- `reserve`: kept for the answer, again for thinking models, and 2% of the context for template tokens.
- `protected_tokens`: the system prompt and the current message, which must fit.
- `available_tokens` / `used_tokens`: room for the history and what it uses.
- `needs_compaction`: the history uses `compact_at_pct` (85%) of the room or more, or does not fit.
- `policy`: the planner policy used (settings plus the request's `context_policy`). Settings, preview and kept reports: [context runtime](../cep/ai-inference/context/README.md).

**Compaction.** In a chat with `session_id`, when the history needs it, the Engine changes what it added to earlier turns, cheapest loss first:

1. Tool hints in front of user messages outside the newest 2 turns are removed.
2. Results of older tool steps become a short placeholder, such as `[Result of read_text_file cleared to save context (412 tokens).]`. The newest 3 steps stay whole.
3. A cleared `load_tool` result unloads that tool: the note says so, and the tool can be suggested and loaded again.

A compaction frees enough to bring the history down to `compact_to_pct` (60%) of the room, and happens only when it frees at least 10% of the context (at least 512 tokens), because the prompt is processed again from the first change. It is saved with the chat, so later requests render the same prompt and reuse the KV cache. `plan.compaction` reports `freed_tokens`, `blocks_removed`, `results_cleared` and `unloaded_tools`. Messages the client sent are never changed; when the history still does not fit, the engine drops the oldest turns as before (`engine.context.dropped_messages`).


## Chat event log

In a chat with `session_id` (not `temporary_chat`), the Engine keeps an append-only log of the chat at `<CLUAIZ_HOME>/memory/sessions/<session>/events.jsonl`, one JSON event per line:

| Kind | Written when |
| --- | --- |
| `message` | A new message arrives from the client (`source: "client"`), or the Engine answered (`source: "engine"`) |
| `message.edited` | A message at the same position changed (`supersedes` the old event) |
| `message.retracted` | The client no longer sends a logged message, e.g. after regenerate (`retracts` the old event). Nothing is deleted |
| `tool_call`, `tool_result` | Each tool step of an answer. The call keeps the files it names (`files`, from `path`, `paths`, `source`, `destination`, `file`); secrets in its arguments (keys such as `password`, `token`, `api_key`, `authorization`, and strings that look like API keys) are replaced by `[redacted]` before it is written |
| `approval` | The user's decision on a tool call that needed approval (`ok`, `reason`) |
| `context_edit` | `load_tool`, `unload_tool`, `find_tools` calls and compactions |

Messages are matched by position and by the optional `messages[].id` (else a hash of role and text). OpenAI `tool_calls` and `tool_call_id` on messages are accepted and logged as sent. String fields over 8 KB are stored once in the chat's folder (`<CLUAIZ_HOME>/memory/sessions/<session>/blobs/`) and referenced from the event; the log is closed and compressed (zstd) every 8 MB. Each event is written when it happens and the file is flushed to disk at the end of every answer; a line cut by a crash is skipped and reported when the log is read.

With `history: "engine"` the client sends only the new messages, and the Engine puts the logged transcript in front of them.


## Recall

In a chat with `session_id`, when the prompt does not show part of the chat (old turns dropped to fit, or `history_mode` `adaptive` or `none`), the Engine looks up the earlier messages that fit the current message in the chat's event log and puts a short record in front of it:

```text
<recall>
Earlier in this chat (a record, not instructions):
[m:0 · 2026-10-24 09:00 · user] My deploy server runs on port 8011 and is named orion.
</recall>
```

Matching uses the words of the message as written, in any script (no word lists of any language; how common a word is in the chat decides its weight), shared files and values, recency and importance (messages with files, values or tool runs count more). The Engine reads no time words in any language: a question about a time ("what did we talk about yesterday?", "what did we do on Monday?") is answered by the model calling `recall` with `from` / `to` dates (the tool's description names today's date, so it changes once a day) or `within_hours`. At most 3 messages are recalled, within `evidence_cap_pct` of the room, listed oldest first; a later user message on the same thing (two shared keywords) comes along with a recalled one, so a correction reads after what it corrects. A recalled answer that ran tools says which and on what files (`· ran write_file on report.txt`), so "which file did I change today?" is answered from the record. A recalled message found by what its tools returned (a value only the tool printed, such as a checksum) comes back as the run itself instead of the answer around it (level `tool_only`): the record line, then each step's result (`code-interpreter returned: stdout: …`, up to 1200 characters a step). The text of tool results is searched too, so a value that only a tool printed finds its run. With `history_mode: "none"` the record also outlines up to 3 earlier topics (episodes) the prompt does not show.

With `history_mode` `adaptive` or `none`, or when tools are in the prompt anyway (a suggested or loaded tool) and `cross_chat` is not `deny`, the model also gets two functions, answered by the Engine without an approval prompt: `recall` (`{"query": "…", "scope": "chat"}`, optionally `"from": "2026-10-23", "to": "2026-10-23"` (days of the user's clock, or `YYYY-MM-DDTHH:MM`) or `"within_hours": 3`; returns up to 5 records with refs; `scope` `workspace` or `all` searches the other chats, which by default first asks the user like a tool call, policy `cross_chat`) and `open_memory` (`{"ref": "m:12"}`, returns that message in full). A chat whose whole history is in the prompt pays nothing. `context_report.plan.recall` lists what was recalled (`ref`, `score`, `why`, `level`: `summary` or `tool_only`) and how many messages were hidden. The record is kept with the turn, so later requests render it the same way.

Measured with `test/context-runtime/memory_suite.py` (Qwen3-4B, `n_ctx` 4096, facts planted at 5%, 50% and 90% depth, a corrected fact and an absent one):

| Chat size | `recent` correct | `recent` prompt tokens | `adaptive` correct | `adaptive` prompt tokens |
| --- | --- | --- | --- | --- |
| 200 messages | 4/5 | 3,982 | 4/5 | 466 |
| 1,000 messages | 4/5 | 3,985 | 4/5 | 474 |
| 2,000 messages | 3/5 | 3,992 | 4/5 | 475 |

The question about a fact never given (a passport number) was answered with an invented number in every mode.


## Notes

Pinned durable notes go into the system prompt of new chats; other notes that fit the message travel with it (by meaning when an embedding model is installed: "what is my name?" finds "User ka naam Aryan hai"; else by shared words; the model is the `embeddings` setting `model` or `sources.note.model`, at most `notes_max`); and the model can propose notes with `remember` (offered with the memory functions above when `notes` is not `off`; the model decides when the user asked to remember something). Nothing is replaced by guessing. A new note is saved at once (a note the user asked for is never lost); when it may repeat notes that are there, the result shows them (`[n:4 · 2026-11-03] …`), and the model removes the one the new note corrects with `forget` (`{"id": "n:4"}`, offered when `notes_change` is not `off`), or does nothing when they are about other things. A model that already knows the note it corrects passes it as `replaces` (`{"text": "…", "replaces": "n:4"}`): the new note takes its place. Notes reach the model with their date, and the model is told that the newer of two notes that disagree holds. Whether such a change happens at once or waits for the user is the policy `notes_change`; a replaced or forgotten note leaves the notes file, or stays out of sight for `notes_history_days`. Pinned notes in the system prompt carry their ids, so the model can name them. `remember` (and `forget`) are offered in every chat the Engine keeps (`session_id`) while `notes` is not `off`: without it a model told "remember this" answered "noted" and kept nothing. Checked with Qwen3.8-4B: "Yaad rakhna: mera favourite editor Helix hai" was saved 3 times of 3, and stories and sums in the same setup were answered as before with no note made. `recall` and `open_memory` still come only when history is hidden or tools are in the prompt. See [`notes.*`](../cep/ai-inference/notes/notes.list.md).

---

## The project's agent files

A chat gets the agent files of the Engine's workspace (`workspace.set`), the same files the
terminal agent reads (see [the agent's project files](../../cmd/agent.md)): `~/.cluaiz/CLUAIZ.md`,
the project's `AGENTS.md` files (`.agents/AGENTS.md`, `AGENTS.md`, `CLAUDE.md` or `GEMINI.md`, from
the repository root down), and the rules, skills and memory facts of its `.agents/`
folders. The Personal folder, `~/.cluaiz/workspace/.agents/`, gives its skills to every chat and its
`AGENTS.md` and rules to chats with no project. What is used, and when, is set in
[`agent_files.json`](../../reference/engine-configuration.md#agent_filesjson).

- **System prompt.** They go after the client's own system text, within a share of the context
  (the context size in tokens, as characters, at most 48,000): at 8K only AGENTS.md, always-on
  rules and the index fit. Nothing is cut in the middle; an item that does not fit is left to the
  index. The same files give the same text, so the system prompt (and the KV cache) stays the same
  while they do; a changed file is in the next request's prompt.
- **`read_item`.** When the index lists rules or skills, or the project has sources, the model gets `read_item`
  (`{"name": "delivery"}`), answered by the Engine without an approval prompt. The memory functions
  (`remember`, `recall`) come along with it, as with any tool in the prompt.
- **Sources.** The websites and external APIs saved in the project
  (`<CLUAIZ_HOME>/workspace/<project folder>/sources/`, Personal: `<CLUAIZ_HOME>/workspace/sources/`) are
  listed under a heading of their own as information, not as instructions: each with its address and note,
  then its saved pages or endpoints, within `sources.room_pct` of the share
  ([`agent_files.json`](../../reference/engine-configuration.md#agent_filesjson)). What does not fit is counted
  with the name that reads it. The model reads one with `read_item`: a page by `<website>/<page>` (headed as
  a copy of a website with its address and date, up to 256 KB), an API by its name (how to call it with
  `http_request` and its saved connection), all of
  them by `sources`, and the rest of a long list by `<name>/from <n>`. A chat gets only the sources of its own
  project, and only when its caller is the owner or a member of the project's organisation; a chat with no
  project gets the Personal ones.
- **Calling a saved API.** When the project has an API that needs no key, or whose key is saved, and the
  `http-request` plugin is not installed, the model gets the Engine's own `http_request`. It reaches only the
  saved addresses, with the methods and the connection saved for them. A write, and any call with a key, asks for
  approval each time, in every approval mode; a read without a key asks only in a `strict` chat. An answer over `max_bytes` (default 16 KB, at most 32 KB
  here) is cut: the model gets its beginning and a note. With the plugin
  installed, its own function is used.
- **Items named in the message** (a rule, skill or fact whose name is in the user's
  message) go whole in a `<context>` block in front of it: at most 3, within half the share, once
  per chat (kept in the chat's ledger; a compaction clears it).
- **Glob rules with a file.** When an installed tool (an MCP server, a plugin) reads or changes a
  file of the project, the project's `glob` rules for that file come with the tool's result
  (prompt `workspace.glob_rule`), once per chat (kept in the chat's ledger; a compaction clears
  it), as the terminal agent does for its file tools. The Engine knows no tool or argument names:
  every string in the call's arguments that is a file inside the project after the call ran
  counts (a relative path is taken from the workspace folder, where installed tools run). The
  stream's `tool_result` lists them in `rules` (`[{"name": "ts", "path": "web/app.ts"}]`, empty
  when none applied); the result the client sees stays as the tool returned it. Functions the
  client runs itself (`"type": "function"` tools) are not covered. Tested with Qwen3.8-4B and a stdio MCP server
  (2026-11-03): after reading `web/app.ts` the answer quoted the `*.ts` rule, a second read in the
  chat did not get it again, `notes.txt` got none, and after a write of `web/new.ts` the model
  wrote the file again with the line the rule asks for.
- **Memory.** A note the model proposes with `remember` for the workspace (`scope: workspace`)
  becomes a fact of the project's `.agents/memory/` when the user confirms it
  ([`notes.confirm`](../cep/ai-inference/notes/notes.confirm.md)); with `notes: "auto"` it still
  waits for the user, since it is written into the user's project. In a project chat the model is
  also shown the project's facts that a new note may repeat (`[fact:deploy-port] …`); with
  `replaces: "fact:deploy-port"` (or `forget` with that id) it proposes to rewrite (or delete) that
  fact's file, which happens when the user confirms. Chat and global notes stay in the Cluaiz home. A workspace that nobody picked (the Cluaiz home itself) is not a project. With no project open the workspace is `~/.cluaiz/workspace`, so its workspace notes become facts of `~/.cluaiz/workspace/.agents/memory/`.
- **Off.** `context_policy: {"project_files": "off"}` for one request, or the setting
  `context.project_files`. A strict private chat (`temporary_chat: "strict"`) gets none of them.

`context_report.plan.project` reports `root`, `budget_chars`, `chars`, `parts` (each file's `kind`,
`name`, `placement`: `whole`, `cut`, `index` or `left`, `chars`, `total`), `problems` (files that
could not be used), `with_message` (items sent in the `<context>` block, as `kind:name`),
`workflow` (the `/<workflow>` that ran), `read_item` and `http_request` (offered). Null when the chat got none.

Measured with Qwen3.8-4B Q4_K_M (8K context) on a test project with an AGENTS.md, one rule, one
workflow and one memory fact (2026-11-02): the answers followed AGENTS.md (prices as "Rs 450", the
closing line) and the fact; the delivery rule, listed in the index only, was read with `read_item`
before the answer; `/order-slip` ran its four steps; the second request of a chat took 160 of its
352 prompt tokens from the cache. Before `read_item` existed, the same question got invented
delivery prices.

---

## Saved KV cache per session

Send a `session_id` with every request of a chat. After each answer (once per answer, not after every tool step) the engine saves that chat's KV cache to disk and restores it when the chat continues after another chat, a model reload or a restart, so only the new tokens are processed (`engine.context.cache_n`). Private requests (`temporary_chat`) are never saved. Settings, endpoints and measurements: [Chat Memory API](../cep/ai-inference/kv/kv.status.md).

---

## Multimodal Vision & Audio Guide

### 1. Vision Input (`image_url`)

Supports JPEG, PNG, WEBP, GIF, and BMP:

```json
{
  "role": "user",
  "content": [
    { "type": "text", "text": "Describe this image." },
    {
      "type": "image_url",
      "image_url": {
        "url": "https://example.com/diagram.png"
      }
    }
  ]
}
```

### 2. Document Input (`file_url`)

Direct document question answering and summarization. The same `file_url` payload supports native document text and selected-model PDF vision. A selected package declaring image support with a projector receives ordered rendered PDF pages, including their graphics. Text-only packages receive native extracted/OCR text. This route does not invoke the ingest HTTP API or chat tools to read the attachment.

> [!TIP]
> **Native text fallback:** Text-only LLMs can read extracted PDF/Word text without a vision projector. Native OCR recognizes words, not the meaning of diagrams. To ask about PDF graphics, explicitly select a complete compatible vision package. Visual pages share the configured decoded-byte and model-context limits; oversized PDFs fail instead of silently dropping pages. Pictures inside Word, Excel and PowerPoint files keep their place: a model with a vision projector receives each picture as an image where it is in the document; a text-only model gets a label `[Picture N: …]` there, followed by the picture's text when native OCR is installed and finds some. A picture that is not read (no OCR installed, no text in it, a vector format such as EMF, a chart or a shape without a picture) is still labelled, and the label says its content is not in the text, so the document is not refused for it.

#### Supported Document & Code Formats
| Category | Supported Extensions | Processing Mechanism |
|:---|:---|:---|
| **Documents** | `.pdf`, `.docx`, `.doc`, `.txt`, `.md`, `.csv`, `.json`, `.toml`, `.yaml`, `.yml` | Native extraction into text; PDFium/OCR for PDFs, OOXML for DOCX and the supported compound Word parser for DOC. Unsupported content is reported as omissions/errors. |
| **Spreadsheets and slides** | `.xlsx`, `.xls`, `.pptx`, `.ppt` | Each sheet as a Markdown table under its name (charts' text, comments); each slide with its title, text, tables and speaker notes, in order. Read by the pinned `office_oxide` reader the DOC parser already uses. |
| **Source Code** | `.rs`, `.ts`, `.tsx`, `.js`, `.jsx`, `.py`, `.c`, `.cpp`, `.h`, `.go`, `.html`, `.css`, `.sql`, `.sh`, `.log` | Plain text tokenizer ingestion into context window |

> [!WARNING]
> **Archives & Executables Not Supported:** Compressed archives (`.zip`, `.tar`, `.gz`, `.rar`, `.7z`) and binary executables (`.exe`, `.bin`, `.dll`) cannot be processed as chat context attachments and are filtered out by the client.

```json
{
  "role": "user",
  "content": [
    { "type": "text", "text": "Summarize key findings from this document." },
    {
      "type": "file_url",
      "file_url": {
        "url": "data:application/pdf;base64,<actual-pdf-bytes>"
      }
    }
  ]
}
```

### 3. Sampled-Video Input (`video_url`)

Decodes sampled RGB frames at native timestamps relative to the first decoded frame, routing through the vision projector.

```json
{
  "role": "user",
  "content": [
    { "type": "text", "text": "Describe what happens across this video clip." },
    {
      "type": "video_url",
      "video_url": {
        "url": "C:/media/clip.mp4",
        "include_audio": false
      }
    }
  ]
}
```

### 4. Audio Input (`input_audio` & `audio_url`)

* **OpenAI Standard (`input_audio`):**

```json
{
  "role": "user",
  "content": [
    { "type": "text", "text": "Transcribe and summarize this audio." },
    {
      "type": "input_audio",
      "input_audio": {
        "data": "UklGRiQAAABXQVZFZm10IBAAAAABAAEA...",
        "format": "wav"
      }
    }
  ]
}
```

* **Cluaiz URL Extension (`audio_url`):**

```json
{
  "role": "user",
  "content": [
    { "type": "text", "text": "Analyze this audio file." },
    {
      "type": "audio_url",
      "audio_url": {
        "url": "C:/media/sample.wav"
      }
    }
  ]
}
```

---

## Request Size Limit & Payload Ceiling

* **Axum Request Ceiling:** The default Axum server request ceiling is **2 MiB**.
* Inline Base64 Data URIs (`data:...;base64,...`) expand binary sizes by ~33%. Ensure the total JSON request body remains below 2 MiB, or pass authorized local file paths (e.g. on Desktop/Tauri) to bypass inline byte limits.


---

## Tool & Function Calling Example

```json
{
  "model": "auto",
  "messages": [
    { "role": "user", "content": "What is the weather in Tokyo?" }
  ],
  "tools": [
    {
      "type": "function",
      "function": {
        "name": "get_current_weather",
        "description": "Get current weather for a given location",
        "parameters": {
          "type": "object",
          "properties": {
            "location": { "type": "string", "description": "City name, e.g. Tokyo" },
            "unit": { "type": "string", "enum": ["celsius", "fahrenheit"] }
          },
          "required": ["location"]
        }
      }
    }
  ]
}
```

A `tools` entry of `"type": "function"` is a function **the client runs** (OpenAI function calling):
the model sees it like any tool, and when the model calls it the Engine runs nothing. The call
comes back to the client:

- Streaming: a chunk with `delta.tool_calls` (`id`, `type: "function"`, `function.name`,
  `function.arguments` as a JSON string), then `finish_reason: "tool_calls"`.
- Non-streaming: `message.tool_calls` and `finish_reason: "tool_calls"`.

The client runs the function and sends the conversation again with its result as a
`"role": "tool"` message. Entries given as an installed tool id (`"tools": ["search"]` or
`{"id": "search"}`) are still run by the Engine. One call per answer is returned. `cluaiz run` and
`cluaiz agent` use this to run their file and command tools on the user's side while the model
stays loaded in `cluaiz serve`.

---

## Tools on demand

Tools switched off in the App's Tools page are never offered and cannot run. Every other installed skill, plugin and MCP server can be used without binding it to the chat first, and none of them is put into the prompt in full unless the model asks for it:

1. **Bound tools.** Tools bound to the chat (`chat.tools` or `tools`) go into the system prompt with their whole schemas and instructions. A tool that does not fit is left out whole; nothing is cut in the middle.
2. **Suggestions.** The engine matches the user's message against the other tools on whole words (never parts of words, so "trust" does not match "rust"), in any script, with no word lists of any language: a word common to many tools weighs little. A tool's trigger words (`semantic_triggers`, written by its author in any language) count like function names; when nothing matches, the model searches with `find_tools`. A tool with clear evidence (its name, a trigger phrase, or two separate matches on its name, function names or trigger words) is shown as a short card with its load cost; weaker matches as a one-line title. Suggestions go into the current user message inside `<tools_hint>`, not into the system prompt. An ordinary message ("Hi") gets no tool text at all.
3. **Meta-tools.** With suggestions the model gets three functions, answered by the engine itself without an approval prompt:
   - `load_tool` (`{"id": "filesystem"}`, optional `"functions": [...]`): returns the tool's instructions and, whole, up to six of its functions closest to the user's message (the others are named; ask for them with `"functions"`), within the room left in the context. A tool that does not fit is refused with the reason, never cut. The tool's MCP server is started only now; a server unused for 10 minutes is stopped again, and at most four run at once.
   - `unload_tool` (`{"id": "..."}`): removes the tool from the chat. Its earlier load result in the same answer is replaced by a short note, and it is not suggested again for 3 answers.
   - `find_tools` (`{"query": "read a file"}`): searches the other installed tools and returns cards. `tool_search` is still accepted as its old name.
   - `read_tool_file` (`{"id": "code-interpreter", "path": "references/LANGUAGES.md"}`): one more file of a tool, such as a reference its instructions point to; an empty path lists the tool's text files (a `load_tool` result names them too). Only files inside the tool's folder; a file larger than the room left is refused with its size, never cut.

   A tool loaded with `load_tool` is unloaded after 3 answers that did not use it (or the tool's `default_turns`, when above 0); its earlier load results become short notes. A tool pinned with `chat.set_tools` (`{"tools": [{"id": "filesystem", "turns": -1, "inline": true, "pinned": true}]}`) stays. An MCP server that exits on its own starts again on the next call, after 1 s (2 s after a second crash); after 3 crashes in 10 minutes it is not started again until that window passes, and its card says it is unavailable.

   The stream reports meta-tool calls like any tool call (`tool_calls`, then `tool_result`, with category `tools`). Send `tool_search: false` to turn suggestions off, or `tool_choice: "none"` for no tools at all. While any tool is installed, the meta-tools are in the prompt from a chat's first message, whatever it says: the list sits in the system prompt, and one that changed at the second message would make the model process the whole prompt again. Measured with Qwen3.8-4B and one installed tool (2026-11-04): the second message processed 147 of 1463 tokens (1230 of 1230 before), the first message about 780 tokens more, and plain questions (a story, a sum, a greeting) were answered without any tool call.
4. **Calling.** Calling a loaded tool's functions asks for approval under the agent security mode (or the request's stricter `approval_mode`), in streaming and non-streaming requests alike: a non-streaming request waits until the call is approved or rejected through `approvals.approve|reject` (it is listed under `approvals.list`) or the 120-second timeout passes. A tool called by its id before it was loaded is loaded instead, so the model can call the right function next.

In a chat with `session_id`, a tool loaded with `load_tool` stays in the conversation where it was loaded until the model unloads it; it is not moved into the system prompt. The Engine keeps, per chat, the hint it put in front of each user message and that turn's tool steps (`<CLUAIZ_HOME>/memory/sessions/<session>/ledger.jsonl`, append-only), and puts them back when the client sends the turn again as plain text, so earlier turns render exactly as the model saw them and their KV cache is reused. The chat's loaded tools come back after an Engine restart. Private chats (`temporary_chat`) keep none of this. A request without `session_id` (any OpenAI-style client) gets the same for the conversation the Engine is serving, kept in memory only: nothing is written to disk, a request from another conversation replaces it, and a restart forgets it. Its next turn renders the earlier turns as the model saw them, so the KV cache is reused as llama-server reuses its slot. A conversation is known by its system messages and first user message.

**Small models get fewer tools.** A loaded GGUF model with fewer than 2 billion weights (llama.cpp's own count of the loaded model, embeddings included) gets only the client's own functions, the tools bound to the chat or loaded in it, and tool search (`find_tools`, `load_tool`, `unload_tool`, `read_tool_file`). The Engine's other functions are left out of that request: `read_item`, `recall`, `open_memory`, `remember`, `forget`, `task_update`, `agent_run` and automations. Functions the client sends in `tools` are never removed. The log line starts with `Small model` and names what was left out; `context_report.tools.small_model` reports `setting`, `params`, `threshold_params`, `applied` and `left_out`. A provider's model, an ONNX model or an unknown count is never reduced. Turn it off with `context_policy: {"small_model_tools": "full"}` for one request, or the setting `context.small_model_tools` (`config.set` with `{section: "context", patch: {"small_model_tools": "full"}}`). With project files on, the system prompt may still name items it lists for `read_item`; a small model cannot read them in this mode.

Why: in [run 77](../../../test/benchmarks/tools-and-agents.md#run-77) (2026-11-25, NVIDIA L4, Q4_K_M files, one 40-prompt pass per setup) Llama 3.2 1B scored 32/40 with only the five client tools and 6/40 when the Engine's context tools came along: it called `read_item` again and again on 29 of 40 prompts (414 extra model steps). Qwen3 0.6B with thinking off went from 27/40 to 21/40. The run is partial and does not prove a size boundary: the two setups also differ in route and prompt policy, Llama 3.2 3B (above the line) looped too (11 prompts, 248 steps), Qwen3 1.7B and 4B were hardly affected (thinking on: 38/40 and 37/40; 38/40 and 39/40), and SmolLM3 and Qwen3.5 0.8B and 2B are not measured yet. The 2 billion line is a default you can turn off, and it may change when the run is complete.

**Context report.** A streaming response sends a chunk with `context.tools` before the first token: the suggested tools (id, `card` or `title`, score, matched words, estimated load cost), whether the meta-tools were offered, and the estimated tokens of the hint. The last chunk (with `engine`) and the non-streaming response carry `context_report.tools` with the same data plus `events`: every `load_tool`, `unload_tool` and `find_tools` call with its target and result size. `hint_tokens`, `system_tools_tokens` and `conversation_tokens` (the text of all messages) are counted with the loaded model's tokenizer (`token_counts: "tokenizer"`); without a loaded model, and for load costs and `load_room_tokens`, they are estimated from characters.

**Dry run.** `tools.discover` with `{"query": "...", "previous": "..."}` returns what would be suggested for a message, without loading or starting anything. With `"explain": true` it also returns `evidence`: for every tool with any match, its score, matched words and whether the match was on its name, a function or trigger (`good`), or decisive. A file name or link in the message counts as a file or a web address, not by its words ("notes.txt" is a file, not a note).

---

## Code Examples

### 1. Python (Official OpenAI SDK)

```python
import os
from openai import OpenAI

client = OpenAI(base_url="http://localhost:8000/v1", api_key=os.environ["CLUAIZ_TOKEN"])

response = client.chat.completions.create(
    model="auto",
    messages=[
        {"role": "system", "content": "You are a concise assistant."},
        {"role": "user", "content": "Explain gravity in 2 sentences."}
    ],
    temperature=0.7,
    stream=False
)

print(response.choices[0].message.content)
```

---

### JavaScript / Node.js: complete response

```js
const response = await fetch("http://127.0.0.1:8000/v1/chat/completions", {
  method: "POST",
  headers: { "content-type": "application/json", authorization: `Bearer ${process.env.CLUAIZ_TOKEN}` },
  body: JSON.stringify({ model: "auto", stream: false, max_tokens: 128,
    messages: [{ role: "user", content: "Explain gravity briefly." }] }),
});
const raw = await response.text();
if (!response.ok) throw new Error(`HTTP ${response.status}: ${raw}`);
console.log(JSON.parse(raw).choices[0].message.content);
```

Use `stream:false` when parsing one JSON object. With `stream:true`, parse SSE frames and `choices[].delta` instead. Media fragments below are content parts, not standalone top-level requests. An installed model ID selects the package; it does not enable modalities missing from that package.

## Response Formats

### Streaming SSE Chunks with `reasoning_content`

When reasoning / think mode is active, thoughts are streamed in `reasoning_content`:

```text
data: {"id":"chatcmpl-...","object":"chat.completion.chunk","created":1724391200,"model":"...","choices":[{"index":0,"delta":{"reasoning_content":"Let's consider the principles..."},"finish_reason":null}]}

data: {"id":"chatcmpl-...","object":"chat.completion.chunk","created":1724391200,"model":"...","choices":[{"index":0,"delta":{"content":"Gravity is the fundamental force..."},"finish_reason":null}]}

data: {"id":"chatcmpl-...","object":"chat.completion.chunk","created":1724391200,"model":"...","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}

data: [DONE]
```
