<!-- name: Engine API reference
description: Start of the Engine API reference: direct inference routes, CEP controls at /v1/cep, model selection, media payloads and response formats. -->

# Cluaiz Engine API Reference

![HTTP routes: chat, models, embeddings and audio routes, and /v1/cep and /mcp for every Engine-specific method, behind the bearer-token check; /health stays open](../assets/api/route-map.png)


Reference for the Engine's direct inference routes and CEP controls at `/v1/cep`, model selection, media payloads and response formats. Use the endpoint pages below for accepted fields, examples and current limitations.

---

## Base URL & Endpoints

| Protocol | Default Local Endpoint | Description |
|:---|:---|:---|
| **HTTP REST** | `http://127.0.0.1:8000` | Default engine address; use your configured host/port |
| **SSE** | `http://127.0.0.1:8000/v1/chat/completions` | Chat token streaming over HTTP; audio routes have their own event schema |
| **CEP** | `http://127.0.0.1:8000/v1/cep` | Engine control methods (JSON-RPC 2.0); see [cep/README.md](./cep/README.md) |

---

## Authentication & Token Security

Cluaiz utilizes an industry-standard (OpenAI / vLLM compatible) **Bearer Token Authentication Architecture**:

```http
Authorization: Bearer <TOKEN>
```

### Supported Tokens
1. **Configured API Key (`sk-cluaiz-...`):** Created with `cluaiz token` or in the App's Settings; saved in `permission.json`.
2. **Local Session Token:** Automatically generated on boot and stored in `~/.cluaiz/session.token` with restricted (`0600`) POSIX permissions.
3. **OpenID Connect token:** with `auth.oidc` set (`config.set` section `auth`: `issuer` (https), `audience`, optional `role_claim`, `jwks_cache_seconds` default 3600), a JWT that the issuer signed (RS256, checked against the keys its `/.well-known/openid-configuration` names) with that audience, not expired, is the user `u_oidc_<hash of sub>`. The App or a proxy signs the user in and sends the token; the Engine has no login page. Off while `issuer` is empty.
4. **Invitation code (`inv-cluaiz-...`):** made with [`invites.create`](./cep/system/invites/invites.create.md). It opens only `invites.show` and `invites.accept` at `/v1/cep`, once; accepting it gives a person their own API key.

API keys a user may hold are limited by `auth.max_api_keys` (default 5). Roles inside an organisation (`orgs.add_member`): `owner`, `admin`, `member`, `viewer` (reads what is shared, writes nothing).

### Route Enforcement Matrix

| Route | Auth Toggle OFF | Auth Toggle ON |
|---|---|---|
| `GET /health` | Public | Public |
| `/v1/hooks/*` ([automation webhooks](../automation/webhooks.md)) | The trigger's own secret | The trigger's own secret |
| Everything else: `/metrics`, `/v1/cep`, `/mcp`, `/v1/chat/completions`, `/v1/embeddings`, `/v1/audio/*`, `/v1/ingest`, `/v1/models`, `/api/*` | Open | **Bearer Token Required (401)** |

The current middleware bypasses Bearer checks when `api_auth.required` is false. Examples use a real session or configured token; placeholder API keys are not valid authentication. Direct inference runs as the owner; local sources still pass through shared canonical path resolution. CEP callers additionally have their own scopes/roots. A relative path is resolved on the Engine machine, not the browser.

## Direct inference and Engine controls

- **Chat:** [POST /v1/chat/completions](./inference/chat_completions.md), and Ollama's `/api/chat` and `/api/generate` in Ollama's shape ([Coming from Ollama](../get-started/coming-from-ollama.md)). Which OpenAI fields an installed model honours: [OpenAI compatibility](./inference/openai_compatibility.md).
- **TTS:** [POST /v1/audio/speech](./inference/audio_speech.md).
- **STT:** [POST /v1/audio/transcriptions](./inference/audio_transcriptions.md).
- **Embeddings:** [POST /v1/embeddings](./inference/embeddings.md).
- **Ingest:** [POST /v1/ingest](./inference/ingest.md), one final document-processing response.
- **Controls:** [POST /v1/cep](./cep/README.md), JSON-RPC methods for files, system, settings, models, model providers, tools, memory, notes, context, audio tasks and approvals.
- **Model providers:** a model named `<provider>/<model>` from providers.json works in chat, embeddings, speech and transcription; see [Model providers](../engine/providers.md).
- Model-list/download routes, `/health` and `/mcp` retain their individual contracts. See the [complete route reference](../reference/api.md).

These are Cluaiz APIs. Chat and embeddings use familiar route/response shapes. TTS returns a WAV data URI inside JSON, or the WAV file with `response_format: "wav"`; STT takes JSON rather than multipart. Do not assume every option from another provider's SDK is supported.

## Model selection and media routes

`models.list` returns the installed models. Use an exact `id`, and inspect `format`, `supported_tasks`, `metadata` and `experimental`. Task names can use hyphens or underscores. Registry declarations identify candidates; runtime assets still determine compatibility.

PowerShell discovery on the engine's own computer (the configured token/home may differ):

```powershell
$base = 'http://127.0.0.1:8000'
$tokenPath = Join-Path $env:USERPROFILE '.cluaiz/session.token'
$token = (Get-Content -LiteralPath $tokenPath -Raw).Trim()
$headers = @{ Authorization = "Bearer $token" }
$call = @{ jsonrpc = '2.0'; id = 1; method = 'models.list'; params = @{} } | ConvertTo-Json
$catalog = (Invoke-RestMethod "$base/v1/cep" -Method Post -Headers $headers -ContentType 'application/json' -Body $call).result
$catalog | Select-Object id, category, format, supported_tasks, experimental
# Save the Body Payload as request.json after selecting your installed model.
$body = Get-Content -LiteralPath './request.json' -Raw
Invoke-RestMethod "$base/v1/embeddings" -Method Post -Headers $headers `
    -ContentType 'application/json' -Body $body
```

| Goal | Route | Which model to choose |
|:---|:---|:---|
| Chat / document questions | `POST /v1/chat/completions` | `file_url`: native document text; PDF page images for a selected image-capable package with projector |
| Image / video questions | Same chat route, `image_url` / `video_url` | Chat/vision model with matching projector; video audio also requires audio capability |
| Audio questions | Same chat route, `audio_url` / `input_audio` | Audio-capable chat model, not TTS |
| Make speech | `POST /v1/audio/speech` | Compatible ONNX TTS or GGUF speech package |
| Transcribe a recording | `POST /v1/audio/transcriptions` | Compatible ONNX STT package |
| Text vectors | `POST /v1/embeddings` | Compatible ONNX/GGUF text embedding package, including supported EmbeddingGemma-2 text projection |
| Image vectors | Same embeddings route, `{type:"image",source:...}` input | ONNX image embedding graph; GGUF multimodal embeddings are not implemented |
| Extract document text/chunks | `POST /v1/ingest`, omit model | Native PDF/DOCX/DOC/text extraction; scanned pages and images need a vision `model` (PDFium is downloaded on first use) |
| Document or image model processing | `POST /v1/ingest`, select model | Text embedding model for native chunks; ONNX image graph for images/PDF pages; generative GGUF vision model for text |

`/v1/ingest` extracts chunks and can run a selected embedding or vision model. Its HTTP response is the final result; there is no CEP task or polling. `/v1/embeddings` accepts prepared text or image inputs directly. Your application stores, indexes and searches the returned vectors; these routes do not create a persistent RAG database. Retention for chat, speech, STT and direct embeddings is in **minutes** (`0` unloads, positive expires, `-1` retains). Ingest has no per-request retention field; its selected model uses the existing owner's cached lifecycle.

---

## Dedicated API Documentation Modules

### 1. CEP (Cluaiz Engine Protocol)
* [**`POST /v1/cep`**](./cep/README.md): the envelope, errors, tasks, approvals, MCP (`/mcp`, `cluaiz mcp-server`), and the C library (`cep_call` / `cep_free`).
* One page per method, in six categories (the App's API sidebar):
  * [AI & Inference Core](./cep/ai-inference/README.md): `chat.*`, `audio.*`, `voice.*` ([overview](./cep/ai-inference/voice/README.md)), `sessions.*` ([overview](./cep/ai-inference/sessions/README.md)), `notes.*`, `embeddings.*`, `prompts.*`, `context.*` ([overview](./cep/ai-inference/context/README.md)), `kv.*`
  * [Agents, MCP & Tools](./cep/agents-tools/README.md): `tools.*`, `agents.*`, `work.*`, `approvals.*`
  * [Filesystem & Workspace](./cep/filesystem/README.md): `fs.*`, `workspace.*`, `projects.*`, `artifacts.*`, `web.*`
  * [Models & Engine Vault](./cep/models/README.md): `models.*`, `providers.*`
  * [System & Infrastructure](./cep/system/README.md): `system.*`, `config.*`, `storage.*`, `tokens.*`, `security.*`, `users.*`, `orgs.*`, `invites.*`, `activity.*`, `usage.get`, `tasks.*`, `rpc.discover`
  * [Automation](../automation/methods/README.md): `automations.*`
* [openrpc.json](./cep/openrpc.json): every method, machine-readable.

### 2. Dedicated inference domains
* [**`POST /v1/chat/completions`**](./inference/chat_completions.md): conversational dialogue, multimodal input, streaming SSE, reasoning tokens. Control a running stream with [`chat.cancel`](./cep/ai-inference/chat/chat.cancel.md) / [`chat.skip_reasoning`](./cep/ai-inference/chat/chat.skip_reasoning.md).
* [**`POST /v1/embeddings`**](./inference/embeddings.md): vector generation with GGUF/ONNX routing.
* [**`POST /v1/audio/speech`**](./inference/audio_speech.md): text-to-speech; voices with [`audio.voices`](./cep/ai-inference/audio/audio.voices.md), speech tasks with [`audio.run`](./cep/ai-inference/audio/audio.run.md).
* [**`POST /v1/audio/transcriptions`**](./inference/audio_transcriptions.md): speech-to-text; languages with [`audio.languages`](./cep/ai-inference/audio/audio.languages.md).

* [**`POST /v1/ingest`**](./inference/ingest.md): native document/OCR extraction, optional selected-model text/vectors, fifteen file/mode examples.

### 3. Models
* [**`GET /v1/models` & `GET /api/tags`**](./models/list_models.md): installed models in the OpenAI and Ollama formats. Manage them with [`models.*`](./cep/models/README.md).
* [**`POST /api/show`**](./models/show_model.md): one installed model's details and GGUF header (Ollama); the CEP method is [`models.inspect`](./cep/models/models/models.inspect.md).
* [**`POST /api/pull`**](./models/pull_model.md): download a model (Ollama); the CEP task is [`models.download`](./cep/models/models/models.download.md).
* [**`DELETE /api/delete`**](./models/delete_model.md): remove an installed model (Ollama); the CEP method is [`models.delete`](./cep/models/models/models.delete.md).

### 4. Health and metrics
* [**`GET /health`**](./system/health.md): always answers without a token.
* [**`GET /metrics`**](./system/metrics.md): counters in the Prometheus format, when `ops.metrics_enabled` is on.

---

## OpenAI Client Quickstart (Python)

The following example uses the chat completion interface. Other domains have the exact JSON and response contracts described in their own references:

```python
import os
from openai import OpenAI

# Connect to local Cluaiz Engine
client = OpenAI(
    base_url="http://127.0.0.1:8000/v1",
    api_key=os.environ["CLUAIZ_TOKEN"]
)

response = client.chat.completions.create(
    model="llama_3.2_instruct-3b",
    messages=[
        {"role": "system", "content": "You are a helpful AI assistant."},
        {"role": "user", "content": "Explain prefix caching in 2 sentences."}
    ],
    temperature=0.7,
    max_tokens=256,
    stream=False
)

print(response.choices[0].message.content)
```

---

## Standard Error Format

A missing or wrong token (with authentication on) is HTTP 401:

```json
{
  "error": "Unauthorized",
  "message": "API Authentication is required. Provide a valid Bearer token in the Authorization header."
}
```

Direct routes use their documented domain envelopes; JSON parsing/schema rejections can be plain text, and Ingest all-source failures retain `processed_sources`. CEP method failures use JSON-RPC errors, usually with HTTP 200: see [cep/README.md](./cep/README.md#errors).
