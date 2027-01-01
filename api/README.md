<!-- name: api
description: The Engine's HTTP and SSE server (Axum): routes, auth, CEP, providers, and the optional local pipe or socket transport. -->

# HTTP API server (`api/`)

The Engine's HTTP server (Axum, with Server-Sent Events for streaming). It serves the OpenAI-style routes
(chat, models, embeddings, audio), Ollama's routes, `/v1/ingest`, and `/v1/cep` plus `/mcp` for every
Engine-specific method, all behind the bearer-token check. The chat pipeline itself is in
[`src/handlers/chat/`](src/handlers/chat/README.md), CEP in [`src/cep/`](src/cep/README.md), model
providers in [`src/providers/`](src/providers/README.md).

| Topic | Section |
|---|---|
| Which route does what | [Route map](#route-map-srcroutesrs) |
| How a chat model is planned (`system.plan`) | [Chat planner reference](#chat-planner-reference) |
| Skipping thinking while it runs | [Live reasoning control](#live-reasoning-control) |
| Images, audio, video and documents in a request | [Attachment client examples](#attachment-client-examples), [Native image/audio chat contract](#native-imageaudio-chat-contract), [Native document API contract](#native-document-api-contract) |
| Speech and embeddings with ONNX models | [ONNX audio API reference](#onnx-audio-api-reference), [ONNX embedding API reference](#onnx-embedding-api-reference) |
| What each model can do | [Model capability reporting](#model-capability-reporting), [ONNX task capability and readiness reference](#onnx-task-capability-and-readiness-reference) |
| Proof runs with real models | [Tests](#tests); results are recorded in [`test/benchmarks/`](../test/benchmarks/README.md) |
| Files, tests, decisions, open items | [Source files](#source-files), [Tests](#tests), [Decisions](#decisions), [Pending](#pending) |

An explicit local OS transport can serve the same router with
`cluaiz serve --native-endpoint <local-pipe-or-socket>`, without a TCP listener.
Its mandatory session authentication, framing, lifecycle and platform limits are
documented in [`src/native/README.md`](src/native/README.md). Plain `serve` retains
the existing HTTP mode. Native transport is host-level connectivity, not a
per-extension authorization boundary.

## Route map (`src/routes.rs`)

![HTTP routes: chat, models, embeddings and audio routes, and /v1/cep and /mcp for every Engine-specific method, behind the bearer-token check; /health stays open](../docs/assets/api/route-map.png)

New Engine features are CEP methods, not new HTTP routes; the HTTP routes are OpenAI's (chat,
models, embeddings, audio), Ollama's (`/api/chat`, `/api/generate`, `/api/embed`, `/api/ps`, `/api/tags`,
`/api/show`, `/api/pull`, `DELETE /api/delete`, `/api/version`), `/health` and `/v1/ingest`. The Ollama chat, generate and embed routes
(`handlers/ollama.rs`) turn Ollama's request into the OpenAI request the chat and embeddings handlers
take, and their answer back into Ollama's shape; the official Ollama Python library worked against them
(run 36, recorded in [`test/benchmarks/api-compatibility.md`](../test/benchmarks/api-compatibility.md)).


## Chat planner reference

`system.plan` accepts a registered `model`, optional `model_path`, and transient `n_ctx`, `batch_tokens`, `ram_buffer_gb`, `vram_buffer_gb` overrides. `n_ctx`: `0` selects Auto, `-1` selects the native maximum, and positive values request a context capped by the model's native limit. Batch tokens must be positive and buffers finite/nonnegative. Invalid values and unknown fields (including removed synthetic `weights_gb`/`total_layers`) return CEP `-32602`. A plan request never persists settings or loads model weights.

```json
{"model":"<registered-chat-id>","n_ctx":8192,"batch_tokens":128}
```

| Response field | Meaning |
|---|---|
| `model_info.context_window` | Native **total** context capacity from the selected GGUF. |
| `model_info.inputs` | Only positively declared native modalities: `type`, `available:true`, and decoder `formats` for media. Text is `{"type":"text","available":true}`. Here availability means the model declares the input capability, independent of loaded-session state. Unsupported/unknown types and `support`/`reason` fields are omitted. |
| `model_info.attachment_processing` | Optional engine preparation routes. Video has `input:video`, `output:image`, `processing:sampled_frames` and decoder `formats`. Omitted when no image declaration or loadable video decoder exists. This is separate from native model inputs. |
| `active_user_settings` | Relevant **saved** controls under their settings-file names. Null/Auto stays null/Auto; it is not replaced by a planner decision. Saved `custom_context_window:0` means Max, whereas the request's `n_ctx:0` means Auto. |
| `request_overrides` | Only explicitly supplied overrides; omitted for a plain model-only request. |
| `execution_plan` | Chosen context, batch/micro-batch, KV type, placement, layer split, mmap, budgets, disk streaming and decision reasons. |
| `hardware_info` | CPU identity/cores/threads and live RAM/VRAM with the buffers used by this plan. |
| `candidates` | Existing placement alternatives and their memory/feasibility calculations. |

Prompt tokens and generated tokens share the chosen total context. The planner has no prompt and therefore does not invent a separate `max_output_context`. Chat responses omit `supported_attachments`, `package_capabilities`, overlapping input lists, local asset paths and unused performance placeholders.

Inputs describe the selected model package's positive declarations, independently of which model/projector is currently loaded. `available:true` denotes that positive capability declaration; it is not a loaded/readiness or successful-inference claim. The planner does not label unloaded media as false or claim a loaded pairing has been tested. The subsequent chat request still validates the actual model/projector, assets and supported encoders, and returns a real error if execution cannot proceed. Consumers can offer the declared input types; a video preparation route additionally requires an image-capable model. An `attachment_processing` route means the engine can prepare timestamped image frames; it does not assert native MP4 input. Decoder descriptors retain all supplied extension aliases (for example jpg/jpeg), deduplicating identical extensions only. A particular file still requires valid supported tracks/codecs. Clients send `text`, `image_url`, `input_audio`/`audio_url`, and `video_url` parts through the existing chat API described below.

The Chat path reads only the selected registry entry and reuses bounded immutable GGUF headers while their canonical path/size/mtime match. It recalculates placement from current settings and live memory on every request. Package/config/projector metadata is refreshed; planning does not inspect the loaded session's readiness. ONNX model-plan response fields keep their existing separate contract.

## Live reasoning control

`chat.skip_reasoning` is a CEP method (`POST /v1/cep`, same engine URL and Bearer authentication as chat). Send `{"stream_id":"<id from the running chat SSE>"}` after `/v1/chat/completions` with `stream:true` has started. A sample ID is not an active request.

The result is `{"stream_id":"<same id>","status":"skip_requested"}`. This acknowledges the signal, not completion. Continue reading the original SSE: native generation forces its actual template reasoning-end sequence, the parser changes phase on that sequence, and `choices[].delta.content` carries the answer. The final `engine.thinking.ended_by` report identifies an accepted native `skip`; `[DONE]` finishes the stream. The model may still explain its answer after reasoning ends.

Unknown/completed IDs return `-32004` `stream_not_found`; streams without enabled native reasoning control return `-32005` `reasoning_unavailable`; unavailable registry locking returns `-32010` `stream_control_unavailable`. Authentication failures return HTTP401. Repeated requests for an active eligible stream are idempotent signal requests. Skip is request-scoped and observed between native operations; it is not a hard real-time interrupt. `chat.cancel` remains separate.

## Attachment client examples

### Optional selected-model ingestion

`/v1/ingest` keeps one source authorization/resolution loop. Native mode uses the shared document service. Selected text embedding models receive real extracted chunks; selected ONNX image graphs receive decoded images or sequentially rendered PDF pages. Generative GGUF processing uses `EngineHost` directly, with its existing planner, media admission and fingerprint checks. It does not enter the chat agent/tool controller or create a persistent chat session. A missing vision projector is rejected before visual model loading; explicit native-first text processing can still use a text-capable backbone.

```mermaid
flowchart TD
    A["Ingest source + optional installed model"] --> B["Shared source authorization and byte limits"]
    B --> C["Native PDF text / Word / text extraction"]
    B --> D["Image decode or one rendered PDF page"]
    C --> E["Native text/chunks without a model"]
    C --> F["Shared ONNX/GGUF text embedding executor"]
    C --> G["Selected GGUF backbone processes extracted text"]
    D --> H["Shared ONNX image embedding executor"]
    D --> I["Selected GGUF vision model + matching projector"]
    E --> J["Bounded per-source results, warnings and errors"]
    F --> J
    G --> J
    H --> J
    I --> J
```

The implementation is in `handlers/ingest/` (`mod.rs`, `model.rs`) and the shared executor in `handlers/embeddings.rs`. Image vectors are not text. File type/MIME and actual model signatures determine processing; installation directory names do not establish runtime support. Request/response examples and error semantics are in the [ingest reference](../docs/api/inference/ingest.md).

For live attachment stages on chat SSE, add `return_progress:true` and handle named `cluaiz.progress` events separately from answer deltas. Read the exact fields, attachment indices, limits and terminal ordering in the [chat processing reference](../docs/api/inference/chat_completions.md#attachment-processing-events). The default contract and ONNX task SSE remain separate.

Use the App's configured engine URL and session/API Bearer token. These JSON requests go to that URL, with `Content-Type: application/json` and `Authorization: Bearer <token>`. These routes act as the owner; paths are canonicalized by `cep::roots`. Do not hardcode a port or model ID. Chat, `/v1/cep` (ingest, audio tasks), audio and embedding routes use a bounded inline-JSON ceiling of `4 * ceil(media.limits.max_input_bytes / 3) + 2 MiB`, allowing base64 expansion plus the ordinary JSON/text envelope. It refreshes from current settings on each request. Larger requests return HTTP413 with `error.type:request_too_large`; decoded-media, context and live-memory checks still apply separately. Other JSON routes retain Axum's default ceiling. Multipart upload/file-ID storage is not provided by these routes.

The daemon and CLI resolve `session.token` through the same `EnvironmentManager` selected home (default `~/.cluaiz`, or the configured `CLUAIZ_HOME` / portable home). Separate test/embedded homes keep separate token files. An already running daemon retains its in-memory token until restarted; rebuilding source does not update that process.

| App action | HTTP route | Required model/task |
|---|---|---|
| Image or audio chat | `POST /v1/chat/completions` | Selected compatible GGUF and projector |
| Sampled-video chat | Same chat route, `video_url` | Packaged decoder plus selected image-capable GGUF/projector; soundtrack also requires audio support |
| Extracted-document chat | Same chat route, `file_url` | Selected text-capable GGUF; no projector required for text-only requests |
| Speech recognition | `POST /v1/audio/transcriptions` | Selected supported ONNX STT package |
| Speech generation | `POST /v1/audio/speech` | Selected supported ONNX TTS package |
| Text vectors | `POST /v1/embeddings` | Selected compatible ONNX graph or GGUF sequence-embedding model |
| Image vectors | `POST /v1/embeddings` | Selected supported ONNX image embedding graph |
| Document content preview | `POST /v1/ingest` | Omit model for native extraction; optional model processing is described in the [ingest reference](../docs/api/inference/ingest.md) |

Image chat (`image_url.url` can also be an authorized path or HTTP URL):

```json
{"model":"<selected-chat-id>","stream":true,"messages":[{"role":"user","content":[{"type":"text","text":"Describe this image"},{"type":"image_url","image_url":{"url":"data:image/png;base64,<actual-file-bytes>"}}]}]}
```

Audio chat uses the same envelope with `{ "type":"input_audio", "input_audio": { "format":"wav", "data":"<actual-base64>" } }`, or `{ "type":"audio_url", "audio_url": { "url":"<actual-source>" } }`.

Video chat uses the same route and ordered content array:

```json
{"model":"<selected-chat-id>","stream":true,"messages":[{"role":"user","content":[{"type":"text","text":"Describe what changes over this clip"},{"type":"video_url","video_url":{"url":"<authorized-path-http-or-data-source>","include_audio":false}}]}]}
```

`include_audio` defaults to `false`. Shared media decodes sampled RGB frames, supplies actual timestamps relative to the first decoded frame and sends those through the selected model's existing image/projector path. It does not send an MP4 file directly into model tensors. `include_audio:true` appends the full shared-decoded audio track and requires that selected model's audio encoder; missing/unsupported audio fails explicitly. No synchronized audiovisual-model or general ONNX generative-video route is promised. The sampling/duration/frame/packet/deadline policy is `settings.media.video`; limits and context overflow return errors rather than silently dropping the clip tail. See [native provider ownership and package](../engine/media/providers/ffmpeg/README.md).

Transcription (JSON, not multipart):

```json
{"model":"<selected-stt-id>","input_source":{"type":"audio","data":"data:audio/wav;base64,<actual-file-bytes>"},"stream":false}
```

Speech generation (default voice/speed):

```json
{"model":"<selected-tts-id>","input":"Text to speak"}
```

Read transcription from `output.text`; play TTS `output.audio_data` as the returned WAV data URI. They do not return raw audio bytes. For task SSE use `audio.run` with `task`, `input_source` and `stream:true`, and handle its `chunk`/`done`/`error` events. These differ from chat SSE `choices[].delta` and `[DONE]`.

Text vectors and image vectors:

```json
{"model":"<selected-text-embedding-id>","input":["First text","Second text"],"encoding_format":"float"}
```

```json
{"model":"<selected-image-embedding-id>","input":[{"type":"image","source":"data:image/png;base64,<actual-file-bytes>"}],"encoding_format":"float"}
```

Vectors are at `data[].embedding`. A combined image/text graph can accept auxiliary `{type:"text",text:"..."}`; this does not make it a vision chat model. No automatic switch from failed GGUF chat to an ONNX graph is performed.

Native extraction preview:

```json
{"source":"data:application/pdf;base64,<actual-file-bytes>","output_controls":{"return_text":true},"chunking_strategy":{"type":"semantic","max_chunk_size":512,"overlap":0}}
```

Direct document chat:

```json
{"model":"<selected-chat-id>","stream":true,"messages":[{"role":"user","content":[{"type":"file_url","file_url":{"url":"data:application/pdf;base64,<actual-file-bytes>"}},{"type":"text","text":"Summarize this document"}]}]}
```

Use `GET /v1/models` and `system.plan` with `{"model":"<selected-id>"}` to select a model/task. Distinguish declared `inputs` from loaded `available_inputs`: an unverified lazy session does not mean a declared input must be disabled forever. Missing required helpers/encoder or an unsupported modality must show its actual reason. `supported_attachments` describes wired file processing, not a native PDF input capability.

Handle JSON/SSE `error` even on a streaming HTTP200, HTTP401, HTTP403 with approval details, HTTP413 and decode/runtime failures. Retain the original attachment for retries/history; do not replace it with a filename in the model prompt. Scanned PDF pages need a vision model (PDFium is downloaded on first use); video needs its packaged provider assets. Model/backend quality and App end-to-end behavior require separate acceptance.

ONNX requests with missing known processor/tokenizer/pooling/external-data files return HTTP400 `invalid_model` with the required filenames before fetching/decoding attachment sources or loading a native session. Planner declarations remain separate from readiness and report the same missing-file inventory. A rejected incomplete package does not replace the current valid ONNX resident. Runtime does not guess another model's processor or automatically fetch helpers; explicit installation/completion uses the caller's selected repository.

## Native document API contract

`/v1/ingest` accepts `source` as a locator or ordered array. It uses the same source authorization and extraction service as chat and CLI. Extraction supports UTF-8 text/code (optional BOM), BOM-marked UTF-16LE/BE, legacy Word DOC text, PDF page text and DOCX main-body XML. Without a model, a PDF page without a text layer and an image are omissions with a `vision_needed` sentence (installed vision models, or that none is installed); a selected GGUF vision model reads them, and for a PDF only the pages without text are rendered (PDFium, downloaded on first use into `<CLUAIZ_HOME>/bin`). Select an installed compatible model for text embeddings, ONNX image/page vectors or generative GGUF vision text. The existing model owners execute the request. `namespace`, unknown fields, non-semantic chunking and nonzero overlap are rejected. Prepared chunks can also be sent separately to `/v1/embeddings`.

`processed_sources[]` includes `source`, `status` (`ingested`, `partial`, `error`), MIME, byte chunk size, chunk count, chunks and ordered `parts[]` (`page`, `method`, real `text`, `omissions`, `warnings`). Methods include `pdf_text`, `image`, `docx_xml`, `office_markdown` and `model_text`. `return_text:false` removes chunks and part text but keeps recognition/provenance metadata. Overall `success` requires every source to be ingested; mixed/omitted content is `partial`. The direct HTTP route returns this final result without a task envelope. All native parse failures return HTTP 400; a nested model failure preserves the first source's model HTTP status where available. Direct inference executes as the owner using the shared canonicalizer; CEP principal roots are separate. Partial/per-file failures remain visible in `processed_sources`.

A PDF page with a text layer is read from it (pictures on that page get a warning, not an omission). A page without a text layer goes to a model that reads images as a rendered page image (PDFium, downloaded on first use into `<CLUAIZ_HOME>/bin`, pinned version, size and SHA-256); a text-only model gets an error naming the scanned pages and the PDF is not sent. `image_url` sends real pixels to a selected vision model. DOCX headers/footers and embedded visuals remain omissions. Legacy DOC supplies recovered body/subdocument text without rendering graphics or evaluating fields/macros; incomplete text and parser recovery warnings are reported as omissions. Direct chat refuses still-partial extraction. Password handling and full layout reconstruction remain unavailable. Source/output/ZIP text and raster workspace limits are checked; parser/native internal allocations, stack exhaustion and process isolation are not certified.

Text/code attachment extensions are not repeated in each Chat planner response. An available `text` input uses the shared extraction route; image/audio inputs retain their separate model capability checks. A filename suffix does not prove textual contents. Ordinary text must be UTF-8 or BOM-marked UTF-16; source-code text is passed to the model, not executed. This does not add Office spreadsheets/slides or typed ONNX chat attachment dispatch.

The native video package goes at `EnvironmentManager::media_dir()` (`bin/media`) under the selected Cluaiz home. PDFium is not a package: the Engine downloads the pinned build into `bin` the first time a page must be rendered. See [provider ownership, download and shutdown contract](../engine/media/src/documents/README.md).

## Architecture
```mermaid
graph TD
    Client["Web UI / Tauri Desktop / CLI"] -->|HTTP / SSE| Router["Axum Router"]
    Router --> Chat["handlers/chat: Streaming Chat"]
    Chat --> Parts["Ordered image_url / audio_url / input_audio parts"]
    Parts --> Policy["Shared local-file workspace / approval gate"]
    Policy --> Decode["Shared media prepare_chat: RGB / PCM owners"]
    Decode --> Runtime["EngineHost: paired native model/projector"]
    Policy --> Documents["Shared document extraction: text / PDF / DOCX"]
    Documents --> Text["Actual text through the existing chat sampler"]
    Router --> Ingest["POST /v1/ingest: ordered content / explicit omissions"]
    Ingest --> Documents
    Router --> Models["handlers/models: Vault & Registry"]
    Router --> System["CEP system.plan: execution plan"]
    Router --> Runtime
    System --> P["File-backed package capability evidence"]
    P --> Q["Runtime availability and attachment gate"]
```

## Components

| Module | Responsibility |
|---|---|
| [`handlers/`](src/handlers/) | The HTTP routes other than CEP: chat (`/v1/chat/completions`), Ollama (`/api/chat`, `/api/generate`, `/api/embed`, `/api/version` in `ollama.rs`), models (`/v1/models`, `/api/tags`, `/api/show`, `/api/pull`, `DELETE /api/delete`), `/v1/embeddings`, `/v1/audio/speech`, `/v1/audio/transcriptions`, `/v1/ingest`, `/health` (`src/routes.rs:32-68`). |
| [`utils/`](src/utils/) | HTTP response wrappers, error encoders, and SSE streamers. |
| [`lib.rs`](src/lib.rs) | Starts the server. `forward_load_events` passes the runtime's live chat-model load notices (`cluaiz_runtime::load_events`) to the Engine event bus as `model.load_started`, `model.load_step`, `model.load_retry`, `model.loaded`, `model.load_failed`, `model.load_refused` and `model.unloaded`, so Automation, other listeners and CEP `system.events` (the event ring read by cursor) see loads started anywhere (chat, CLI, flows). |

## Model capability reporting

- **Planner `model_info.inputs`:** positive native model declarations from GGUF/config evidence, not architecture/folder substring matches. Text/image/audio declarations can differ from currently usable inputs.
- **`available_inputs`:** inputs accepted by the wired route with the required assets and trusted loaded model/projector pairing. Native chat routes support text/image/audio; image/audio can remain unverified before lazy projector initialization. The App can distinguish positive declarations in `inputs` from this loaded readiness state.
- **`input_availability`:** each text/image/audio input reports its model-support state, availability and explicit reason (unknown declaration, missing/ambiguous projector, missing encoder, unwired native media dispatch or unverified pairing).
- **`supported_attachments`:** enabled decoder/extractor extensions filtered by the available native input. Image extensions come from readable image formats; audio extensions come from enabled reader descriptors. Registered text/PDF/DOCX extraction routes feed text inputs. PDF support means text extraction with visual/empty-page omissions reported; it does not label a text model as a native PDF model. Video remains unavailable.
- **`package_capabilities`:** current inspected package evidence and projector inventory in planner model info. Installed-model responses persist it under `metadata.capabilities`; `/v1/models` exposes that package snapshot additively. A parsed projector's compatibility remains unknown until the loaded native backend validates it.
- **Scope:** these reports follow the wired native chat route and actual loaded pairing. They do not promise every model, container codec, platform or output modality. Native model chat output remains text. Separate task endpoints have their own contracts; the audio acceptance below does not certify embeddings or vision.

## Native image/audio chat contract

- **Routes:** `POST /v1/chat/completions` is the chat handler for text and supported native multimodal chat; Ollama's `/api/chat` and `/api/generate` reach it through `handlers/ollama.rs`. No backend-specific chat URL is added. An explicit missing model returns an error; an image does not substitute another slot model.
- **Parts:** a message's existing `content` array accepts `text`, `image_url: {url}`, `audio_url: {url}`, `input_audio: {format, data}` with base64 data, and additive `file_url: {url}` for document extraction. URL sources can be HTTP(S), data URIs or authorized local paths/file URIs. Inline audio format hints use the MIME registry. Source decoding preserves message/part ordering. These are Cluaiz request forms, not a claim of full OpenAI upload/file-ID compatibility.
- **Model contract:** selected GGUF image/audio chat requires the declared modality and one compatible projector validated by the native backend. A document is extracted into actual text; a text-only GGUF does not need a projector for that request. Typed ONNX chat media and video remain unavailable. Selecting an unsupported model returns an error without an automatic backend/model substitution.
- **Local access:** a standard route runs as the authenticated owner; local paths are canonicalized (`cep::roots`) before they are read. Tool calls the model makes still go through the agent's security mode and `approvals.*`.
- **Continuations:** both JSON and SSE tool turns keep original decoded buffers/options and regenerate full media context with cumulative tool-result instructions. No text-only KV pivot is used to represent missing media. This preserves input lifetime; an installed plugin/MCP's actual behavior still needs its own acceptance.
- **Errors:** capability/source failures are request errors; permission failures are forbidden responses; runtime generation failures are non-success JSON responses or SSE `error` objects followed by `[DONE]`, not successful assistant prose. A streaming failure may follow already emitted pieces. Axum's existing request-body ceiling still applies.
- **Control:** unique chat IDs and retained per-request cancellation flags scope chat cancellation to its request. This does not certify immediate interruption inside a native encoder call. Legacy text dispatch remains usable.
- **Resource policy:** the configured decoded ceiling and non-zero workspace estimate are charged along with projector weights against fresh remaining memory. Insufficient budget returns an error. The default workspace estimate is conservative configuration, not an automatic model-specific peak measurement; whole-message media history fitting and driver retry remain pending.

## ONNX audio API reference

- **Routes:** `audio.run`, `/v1/audio/speech` and `/v1/audio/transcriptions` use one typed ONNX audio handler. Speech/transcription aliases currently accept JSON and return the existing Cluaiz JSON result format, not multipart uploads or a raw OpenAI audio response.
- **Model/task:** explicit model IDs are matched exactly (case-insensitive fallback), without substring/model substitution. Auto uses a compatible `tts_slot`/`stt_slot` or legacy `audio_slot`, then a deterministic installed package declaring the task. Only declared ONNX `text_to_speech`, `speech_to_text` or `speech_translation` tasks reach this boundary. GGUF image/audio chat remains on the chat route.
- **Sources:** `input_source: {type: "text", data: "..."}` supplies TTS text. STT accepts `url`, `file`, `audio` or `base64`; bare base64 is wrapped in a generic data URI and decoded by actual content. HTTP(S)/data URI reads are bounded. Local reads use the same owner path check as chat; for `audio.run` the CEP caller's paths are checked with `Call::check_path`.
- **JSON:** `stream: false` returns `{status, task, model, info, output: {text, audio_data, segments}}`. STT populates text; TTS populates a real `data:audio/wav;base64,...` value. Segments remain null; unsupported timestamp requests return an error.
- **SSE:** `stream: true` emits actual STT `{status: "chunk", token}` events and one `{status: "done", result: <JSON result>}` terminal event. TTS emits its completed WAV in the terminal event; it does not fabricate token/PCM streaming. Runtime failure emits `{status: "error", error: {type, message}}`. Validation/auth/permission failures are non-success HTTP responses before the stream begins.
- **Options:** this slice uses the current default TTS voice/speed and greedy STT. Explicit unsupported voice changes, speed other than 1, temperature other than 0, beam size other than 1, timestamps/VAD/speaker labels enabled, or instruction prompts are rejected. `speech_translation` requires a declared task and uses the current English translation token; translation quality has separate acceptance requirements.
- **Lifecycle:** `keep_alive: 0` unloads the audio session; null/-1 retain it; positive minutes expire only the still-matching model/settings/request generation. Audio retention never calls the chat unload method.
- **Scope:** cached STT graphs, long-recording chunking, all TTS-family quality, cancellation inside long native calls, GPU/Linux and process memory limits are not implied by this audio API wiring. Image embeddings have the separate contract below.

## ONNX embedding API reference

- **Route:** `POST /v1/embeddings` executes the exact selected installed ONNX package, or the configured embedding slot when no explicit model is supplied. Missing selection/registration, undeclared embedding task and unsupported backend return errors. It does not fall back to a synthetic vector or another model.
- **Text:** `input` accepts a non-empty string or non-empty array of non-empty strings. Items execute in order on the same retained graph. Usage counts the actual tokenizer attention mask, including model special tokens; image-only token usage is zero. This is not a visual-token estimate.
- **Image:** the additive input is an array containing exactly one `{type:"image",source:"..."}` and optional `{type:"text",text:"..."}` parts. Sources reuse chat's bounded HTTP/data/file preparation and local-file permission headers. A single embedding is returned; text parts are auxiliary graph inputs, not separate batch items. Audio/document/video parts are rejected.
- **Graph:** prepared RGB feeds the graph's validated F32 NCHW/NHWC input. A combined graph receives real tokenizer IDs/mask/type IDs for its text branch; an empty auxiliary string still gets the tokenizer's actual special tokens. Text-only input cannot satisfy a graph requiring pixels. An image-only graph rejects a non-empty text instruction it cannot consume.
- **Processor:** `preprocessor_config.json` supplies resize, crop, resample, rescale and RGB normalization. Explicit legacy `CLIPFeatureExtractor` normalization uses its documented integer-to-unit conversion; other missing rescale contracts fail. Crop padding and unsupported interpolation/dtype/topologies fail. Rust interpolation is not asserted to match Pillow numerically.
- **Output:** `{object:"list",data:[{object:"embedding",embedding:[...],index:0}],model,usage}` contains finite normalized vectors from the graph. Named image/text/sentence embedding outputs are preferred; otherwise a single unambiguous output is required. Unpooled text requires explicit `1_Pooling/config.json` for CLS or masked mean pooling. Other ranks/modes, empty/non-finite/zero vectors fail.
- **Options:** `encoding_format` is omitted or `float`; other formats are rejected. `keep_alive` follows the same model/settings/generation lease policy as audio: zero unloads, null/-1 retain, positive values are minutes. Audio and embeddings serialize through one ONNX owner, replacing its resident task when necessary; chat has a separate owner.
- **Limits:** request buffers and batch outputs are checked against configured byte limits. This is not a process-wide native allocation bound. The existing HTTP request-body ceiling applies. GGUF embeddings, general multimodal generation, UI wiring, all packages and GPU/platform coverage are outside this reference.

```mermaid
flowchart LR
    A["Embedding request"] --> B["Exact installed model and task"]
    B --> C["Shared source permission / RGB preparation or text"]
    C --> D["Existing OnnxHost lease and blocking worker"]
    D --> E["Real processor / tokenizer / ONNX graph"]
    E --> F["Explicit pooling and finite normalized vectors"]
```

## ONNX task capability and readiness reference

- **Planner:** `system.plan` accepts an installed ONNX ID or explicit ONNX path. Matching registered paths reuse refreshed metadata. It reports inputs, available inputs, per-input reasons, outputs, attachments, task routes, missing assets and package signatures. ONNX does not enter the GGUF geometry parser.
- **Declarations:** a combined image/text graph can declare both inputs while its standalone embedding task requires an image. Auxiliary text does not imply a text-only route. Legacy category/task labels are separate from available task routes.
- **Readiness:** `available_inputs` and `task_routes[].available` require a successful retained native task for the same package/assets/provider-settings snapshot and known helpers. Before the first request they are empty/false with `onnx_task_session_unverified`; valid task APIs still permit the first declared request to load/validate lazily. The App can offer that request from declarations and distinguish missing files from unverified readiness.
- **Missing assets:** `onnx_helper_assets_missing` and `missing_assets` identify absent known tokenizer/processor/pooling/external files. Presence alone does not certify contents or arbitrary graph support. Zero-retention unload and relevant provider-setting changes invalidate old readiness. ONNX does not require a GGUF projector.
- **Outputs/routes:** embedding vectors use `/v1/embeddings`; TTS text-to-audio and STT audio-to-text use `audio.run`. Image embeddings are not chat text. Attachments come from common decoder descriptors and validated input availability.
- **Hardware:** the captured provider policy is reported; selected EP, peak memory, speed and chat-context limits remain null when not proven. No llama layer/KV estimates are invented for ONNX. `model_size_gb` is package file bytes, not peak/resident allocation.
- **Model list:** `GET /v1/models` adds ONNX `task_support` from the same runtime resolver and persisted signatures. Native GGUF retains its existing planning/pairing behavior.
- **Separate remaining work:** generic load remains native-chat-oriented. `/api/pull` and CEP `models.download` download through the same resolver and installer as `cluaiz pull` (see [pull_model.md](../docs/api/models/pull_model.md)).

```mermaid
flowchart LR
    A["Registry-refreshed declarations"] --> B["ONNX planner / model list"]
    C["Known helper presence"] --> B
    D["Successful current retained task"] --> B
    B --> E["Declared and validated available inputs separately"]
```

## Source files

| File | What it does |
|---|---|
| [`src/boot.rs`](src/boot.rs) | One start for every way the Engine runs: the HTTP / native-pipe daemon (`boot`) and the in-process C library (`boot_in_process`, for `cep_call`) |
| [`src/state.rs`](src/state.rs) | `AppState`: the `EngineHost`, the open workspace folder (at start the empty `<Cluaiz home>/workspace`, made on first start; not the home itself, whose token and config the file tools would see; a client sends its project folder again with `workspace.set` after a restart; `workspace.set` refuses the Cluaiz home itself), the session token for local clients, `permission.json` in RAM, and the CEP engine |
| [`src/auth.rs`](src/auth.rs) | Bearer check and the caller of each request (`Caller`): the session token, or a request without a key while `api_auth.required` is off, is the owner; a Bearer value that matches no key (wrong or revoked) gets 401 `unauthorized` even while authentication is off, so a revoked key cannot keep working (run 130); removing the last key leaves `api_auth.required` as it was; a key from `permission.json` signs in the user it saves (`ApiToken::user_id`; CEP principal `token:<name>`, not owner-only methods). Which tokens are valid and auth on/off are the owner's settings and unchanged. A key's `scopes` and `groups` narrow its principal (`KeyCaller::of`). An open invitation code is `Caller::Invited`: no user, and only the method group `invites` at `/v1/cep`; on any other route it gets 403 `invitation`, because the OpenAI and Ollama style routes know no method groups. Every 401, 403 and 429 has a `code` (`unauthorized`, `token_expired`, `source_not_allowed`, `app_access_off`, `rate_limited`, `too_many_failed_auth`) |
| [`src/auth_guard.rs`](src/auth_guard.rs) | The key checks behind `auth.rs`, each a setting with a default that keeps the old behaviour: expiry (401 `token_expired`), `sources: loopback` (403), request limits (fixed windows, 429 with `Retry-After` and `X-RateLimit-Limit/Remaining/Reset`), wrong keys per client address (`auth.rate_limit.failed_auth_per_minute`), the App origin (`auth.app_access`), the access log (`auth.access_log`) and alerts (`rate_limited`, `bad_key_burst`, `new_ip`, `expires_soon`). Why statics and not `AppState` fields: the counters belong to the process, and tests and boot build `AppState` in several places. Unit tests write their log and alerts to a temp folder, never a Cluaiz home. Tests: `a_loopback_key_is_refused_from_the_network_and_an_expired_key_gets_token_expired`, `a_key_with_its_own_limit_gets_429_with_retry_after_and_rate_headers`, `the_app_origin_is_recognised` |
| [`src/auth_oidc.rs`](src/auth_oidc.rs) | OpenID Connect sign-in: with `auth.oidc.issuer` set, a bearer JWT signed RS256 by a key of the issuer's JWKS (from `/.well-known/openid-configuration`, kept `jwks_cache_seconds`), with `iss` equal to the issuer, `aud` naming the audience, `exp` ahead and `nbf` behind, is the caller `Caller::Oidc` = user `u_oidc_<16 hex of sha256(sub)>` (OpenID Connect Core 1.0, section 3.1.3.7, read 2026-12-05). Why the hash: a subject may hold any characters and must become a safe id. No login page in the Engine (the App or a proxy signs in). Tests: `tokens_are_checked_for_signature_issuer_audience_and_time` (unit, a test key), run 108 (a local issuer, a good, an expired and a wrong-audience token) |
| [`src/routes.rs`](src/routes.rs) | The HTTP routes: the OpenAI routes, Ollama's routes (`handlers/ollama.rs`, `/api/tags`, `/api/show`, `/api/pull`, `DELETE /api/delete`), `/health`, `/v1/ingest`, and CEP (`/v1/cep`, `/mcp`); request body limits (`inline_body_bytes`) |
| [`src/update.rs`](src/update.rs) | Is a newer release out: one request to the GitHub releases list of `cluaiz/cluaiz` (pre-releases included), the same source the installers read; used by `cluaiz self update` and `system.update_check` |
| [`src/url_resolver.rs`](src/url_resolver.rs) | A URL (http, `data:` base64, or file) as a local temporary file for attachments |
| [`src/utils/slots.rs`](src/utils/slots.rs) | The model path of a slot (the active chat or vector model in `permission.json`) or of a model id, and capability notes in the log before a request |
| [`src/voice/`](src/voice/README.md) | The state and rules of a voice call: packets, turns, playback, leases, background work. No HTTP and no model here |
| [`src/handlers/`](src/handlers/README.md), [`src/cep/`](src/cep/README.md), [`src/providers/`](src/providers/README.md), [`src/native/`](src/native/README.md) | Each has its own README |

## Tests

41 contract test files in `tests/` (each starts the router in-process; ignored ones need a model or a
native package) and unit tests in `src/` (providers 76, chat handlers 55, CEP methods 18, others 21):

| File | Tests (ignored) |
|---|---|
| `cep_contract.rs`, `cep_docs.rs`, `cep_system_contract.rs`, `cep_fs_contract.rs`, `cep_exec_contract.rs`, `cep_models_contract.rs`, `cep_tools_contract.rs`, `cep_audio_contract.rs` | 3, 1, 3, 2, 5, 1, 1, 1 |
| `native_contract.rs`, `ollama_delete_contract.rs` | 5, 1 |
| `members_contract.rs`: who sees the names of an organisation's people; who ends the keys of a person taken out, what stays, and a save that fails | 5 |
| `profile_contract.rs`: who changes a person's name and picture, who sees them, and what is refused as a picture | 3 |
| `listed_members_contract.rs`: a chat opened to people by name, in an organisation and in a Personal | 2 |
| `access_contract.rs`: whose personal organisation, what a key is, whose chats a search covers, a folder of somebody else's project, who is named as the maker, a log given back by an app, a preview that writes nothing | 8 |
| `notes_projects_contract.rs`: whose notes and projects a caller reaches, by the methods, in a prompt and in a chat, and into which project a chat is put | 6 |
| `saved_records_contract.rs`: a chat of two people names each in every kind of store, and what cannot be read is named in `system.info` and kept when it is saved again | 4 |
| `cep_prompt_storage.rs` | 1 |
| `embedding_contract.rs`, `tts_hardening.rs` | 2 (2), 1 (1) |
| `media_contract.rs`, `media_resource_contract.rs`, `video_contract.rs`, `document_contract.rs`, `processing_contract.rs` | 4 (2), 2, 2 (1), 2 (1), 1 |
| `ingest_http_contract.rs`, `ingest_models.rs` | 2, 1 (1) |
| `reasoning_contract.rs`, `mtp_contract.rs` | 3 (1), 1 (1) |
| `provider_call_fields_contract.rs`: a Gemini thought signature through `/v1/chat/completions` to the client and back to a fake provider on a local port, also after the history is compacted (no key, no model) | 1 |
| `remember_line_contract.rs`: "remember this" beside a suggested tool still sends the model the line about `remember` and the tool, read from what a fake provider on a local port receives (no key, no model) | 1 |
| `cep_artifacts_contract.rs`, `cep_files_contract.rs`: `artifacts.*` and `sessions.files`, each test with a home of its own | 22 (3), 6 (2) |
| `cep_delete_contract.rs`, `cep_storage_usage_contract.rs`: the bin or for good, putting back, and the space in use | 5, 1 |
| `cep_home_contract.rs`, `cep_login_contract.rs`: which files of the home a key reaches, and that only the owner changes who may call | 5, 4 |
| `context_preview_contract.rs`: what the preview reports of a project is only for who may read it | 1 |
| `skill_call_contract.rs`, `stop_tools_contract.rs`: a called skill is answered at once; a stop ends an open approval and a running command | 1, 1 |
| `voice_overlap.rs`: a call goes on while a background job runs | 1 |

`api` links the runtime and both backends, so these tests build llama.cpp and ONNX Runtime. The test names
and counts above come from the files; they were not rerun for this README.

How to rerun the tests that use a real model (each needs an isolated `CLUAIZ_HOME`, never the owner's
home or port 8000; the `#[ignore]` reason in each file names the other variables it needs):

| Proves | Command |
|---|---|
| Document chat on a text GGUF, scanned page reported as needing a vision model over HTTP | `cargo test -p cluaiz-api --release --no-default-features --test document_contract real_router_pdf_attachment_reaches_text_only_llama --offline -- --ignored --nocapture` |
| Sampled-video chat and planner | `cargo test -p cluaiz-api --test video_contract real_video_api_json_sse_and_planner_reach_selected_vision_model --release --no-default-features --offline -- --ignored --nocapture` |
| ONNX speech and transcription | `cargo test -p cluaiz-api --release --no-default-features --test media_contract real_router_onnx_audio_selected_model_and_retention --offline -- --ignored --nocapture` |
| ONNX text and image embeddings | `cargo test -p cluaiz-api --release --no-default-features --test embedding_contract --offline -- --ignored --nocapture` |
| The real executable end to end (ingest, image, audio, video, ONNX) | `artifact_acceptance` target, see [`test/media_regression/README.md`](../test/media_regression/README.md) |

Results of these runs are not kept here. Recorded runs, with numbers and raw logs, are in
[`test/benchmarks/`](../test/benchmarks/README.md) and `test/cloud/runs/`; the October 2026 acceptance
transcripts that used to be in this file are in the git history of `api/README.md`. Route behaviour is also
exercised by every cloud run.

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| Engine-specific operations are CEP methods on `/v1/cep` (also `/mcp`, the C ABI) | one method set for every transport, with schemas from code and one audit rule (`cep/README.md`) | a REST route per feature |
| OpenAI routes kept as OpenAI defines them | OpenAI client libraries work by changing the base URL (fields an installed model honours or refuses: `docs/api/inference/openai_compatibility.md`, runs 34-37) | Cluaiz-only routes |
| `/health` answers without a key | uptime checks keep working when API keys are on | protect every route |

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| `n` > 1 and `logprobs` are not supported on an installed model; since 2026-11-22 they are refused with HTTP 400 naming the field instead of being ignored (`stop` and `max_completion_tokens` work since run 34, `logit_bias` on GGUF models since 2026-11-23) | OpenAI clients that need them get an error, not the result they asked for | pass them to llama.cpp (see `handlers/chat/README.md`, Pending) |
| Ollama's `/api/create`, `/api/copy` and `/api/push` are not there (`/api/delete` is since 2026-11-26; `/api/copy` needs a registry alias, and today every installed model owns its folder, so a copy that shares it would lose its files when the other is deleted); `/api/show` sends no tensor list (`verbose`) and no `capabilities` | tools that manage models through Ollama's API get 404; clients that read `capabilities` see none | `/api/create` and `/api/push` need a Modelfile and a registry; tensor type names need the ggml type table; capabilities need a mapping from the package capabilities |
| ONNX models show `parameter_size: Unknown` in `/api/tags`, `/api/show`, `/api/ps` (GGUF models get the counted size since 2026-11-22) | Ollama clients show no size class for speech models | a parameter count from the ONNX initializers |
| `api` tests with a real model are not in CI and have no recorded run for the current code | a regression in these routes would go unseen | a CI job with the CPU backend, or a run recorded under `test/benchmarks/` |
