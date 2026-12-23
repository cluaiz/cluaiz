<!-- name: api/src/providers
description: Every call to a model provider in providers.json: request format, signing, reading the streamed answer back, and errors. -->

# Model providers (`api/src/providers/`)

Every call the Engine makes to a model provider listed in `config/providers.json` (OpenAI-compatible services,
Claude, Gemini, Vertex AI, Amazon Bedrock, Azure, NVIDIA, OpenRouter, a local server). It writes the Engine's
conversation in the provider's format, signs the request the way the provider takes a key, reads the streamed
answer back into the Engine's own form (thinking apart, calls as `<tool_call>` blocks), and turns failures
into plain messages and retries. The server's chat (`/v1/chat/completions`), the terminal
(`cmd/src/chat/provider.rs`, `cluaiz agent`), the CEP `providers.*` methods and the media routes all go
through this folder, so they send and read the same.

## At a glance

- **Platform Support:** Windows, Linux, macOS. Network only (`reqwest` with rustls). Sign-ins
  that call a CLI (`gcloud`, `aws`, `az`) need that CLI installed.
- **Reusability Level:** Shared gateway inside `cluaiz-api`; the public items are re-exported
  in `mod.rs` and used by `cmd`.
- **User guide:** [docs/engine/providers.md](../../../docs/engine/providers.md).

## How it works

For an explicit answer limit, a tool continuation sends the smaller of the requested limit
and the remaining budget. A retry keeps that limit. If a provider omits usage, the Engine
estimates generation from stream chunks. A chunk may contain several tokens. Without a
requested limit, the adapter chooses its default. For example, Anthropic requires a limit.

![A chat to a cloud provider: the model name picks the provider, its differences shape the body, the reply stream is decoded into the same blocks as an installed model](../../../docs/assets/engine/provider-call.png)

## Interface
- **Re-exported from `mod.rs`:**
  - Chat: `open`, `Opened`, `Opening`, `Room`, `ProviderRun` (`chat.rs`); `chat_body`,
    `ChatParts`, `Sampling`, `Thinking`, `ThinkMode`, `Effort` (`request.rs`).
  - Format: `Compat`, `ThinkingFormat`, `Wire`, `IdForm`, `chat_url`, `client_tool_call`,
    `client_call_data` (`compat.rs`);
    `openai_conversation`, `openai_conversation_with_parts`, `drop_oldest_turn` (`history.rs`).
  - Stream: `Decoder`, `Read`, `Finished`, `StreamedCalls`, `sse_lines`, `data_of`,
    `delta_reasoning`, `event_usage`, `THINK_START`, `THINK_END` (`stream.rs`).
  - Errors: `Failure`, `classify`, `error_message`, `send_error`, `CONTEXT_FULL` (`errors.rs`).
  - HTTP: `client`, `request`, `Auth`, `ANTHROPIC_VERSION` (`http.rs`).
  - Other: `models`, `test`, `OfferedModel` (`models.rs`); `forward_embeddings`,
    `forward_speech`, `forward_transcription` (`media/`).
  - Helpers in `mod.rs`: `target_for_model`, `target_of`, `named_target`,
    `refuse_provider_model`, `open_server_warning`.
- **Export Type:** Public Rust API of `cluaiz-api`. No C-FFI.
- **Dependencies:** `reqwest`, `serde_json`, `tokio`, `axum` (media responses),
  `cluaiz_core::providers` (providers.json, `Target`, `redact`), `cluaiz_runtime`
  (`HostResponse`, `ContextReport`), `cluaiz_security` (default chat model), `cluaiz_models`
  (installed registry, so an installed model of the same name wins).

## Files
- `mod.rs`:
  - **Logic:** Declares the files, re-exports the API, picks the provider target a request names.
  - **Flow:** `target_for_model` reads providers.json; no model or `auto` means the default chat
    model when that is a provider's; an installed model with the same name wins.
- `compat.rs`:
  - **Logic:** `Compat` holds one field per difference from the OpenAI format: thinking format
    (`ThinkingFormat`: OpenAI, Gemini, Qwen, QwenTemplate, Nvidia, Zai, DeepSeek, OpenRouter,
    Together, Anthropic, None), `reasoning_effort`, the answer-limit field name, usage in the
    stream, call id form (`IdForm`), `reasoning_content` on calls, wire format (`Wire`), prompt
    caching marks for Claude (`prompt_cache`, default on), and `client_call_fields`: the call
    fields that pass between the provider and a client that runs the tool itself (Gemini:
    `extra_content.google.thought_signature`; every other provider: none, so their calls reach
    the client as `id`, `type`, `function` only). `client_tool_call` and `client_call_data` apply
    that list in both directions. A provider whose providers.json sets `compat.thinking` to
    `gemini` gets Gemini's list too (a proxy in front of Gemini's OpenAI API); the list itself is
    not settable. Test: `a_provider_set_to_geminis_format_exchanges_geminis_call_fields`; the
    whole server path: `tests/provider_call_fields_contract.rs`.
  - **Flow:** `Compat::of(target)` detects from the base URL, then applies `compat` from
    providers.json field by field.
- `history.rs`:
  - **Logic:** The Engine's conversation (with `<tool_call>` text) as OpenAI `messages` with
    `tool_calls`.
  - **Flow:** Calls a provider made keep the ids and extra fields it sent (Gemini's thought
    signature); calls another model made keep only names and arguments; then the provider's id
    form, `reasoning_content` on call messages (DeepSeek), no null `content`.
    `drop_oldest_turn` removes the oldest whole turn when a request does not fit.
- `request.rs`:
  - **Logic:** `chat_body` writes samplers, the answer limit, tools, the answer schema and
    thinking. For OpenAI-format providers, the chat handler also passes the request's own
    `tool_choice`, `n`, `logprobs` and `top_logprobs` through `ChatParts.extra`; the request's
    values are written last. `Thinking::of(mode, budget)` maps `on`/`off`/`auto` and a budget to a mode and an
    effort level. `add_thinking` writes thinking in the provider's own field;
    `drop_thinking_off` removes every "do not think" field again.
  - **Flow:** Same function for the server and the terminal.
- `anthropic.rs`:
  - **Logic:** The Anthropic Messages request and its stream (Claude API, Bedrock, Vertex AI).
  - **Flow:** System prompt as its own field; calls as `tool_use`, results as `tool_result` in one
    user message; `max_tokens` always set; thinking as `adaptive` with `output_config.effort`;
    thinking blocks go back with their `signature` before that answer's calls. With `prompt_cache`
    (default on) `mark_cache` puts `cache_control` on the system prompt, the last tool and the last
    block of the last message, so the next step of the same chat reads all of it from Claude's
    cache; a thinking block is never marked. Considered and not taken: marking every turn (Claude
    takes at most 4 marks, and the newest mark already covers everything before it).
  - **Usage:** `cache_read_input_tokens` is counted in the prompt and also kept apart
    (`MessagesStream::cached_tokens`); OpenAI-form providers give it as
    `prompt_tokens_details.cached_tokens` (`stream::event_cached`, DeepSeek
    `prompt_cache_hit_tokens`). The chat report's `cache_n` carries it to the answer's
    `usage.prompt_tokens_details.cached_tokens`. OpenAI
    `tool_choice` is mapped to Anthropic's `auto`, `none`, `any` or named `tool` form when tools exist.
- `http.rs`:
  - **Logic:** One shared `reqwest` client; `Auth` decides how the key is sent (Bearer,
    `api-key`, `x-api-key`, Google token, Entra token, AWS signature, none).
  - **Flow:** `request` builds a request for a target with its auth; `send` sends it with the
    provider's timeouts.
- `google.rs`, `aws.rs`, `azure.rs`:
  - **Logic:** Sign-ins without a key: Google Application Default Credentials (service account
    JWT, user login refresh, `gcloud`), AWS Signature Version 4 (env, credentials file,
    `aws configure export-credentials`), Microsoft Entra (service principal, `az`).
  - **Flow:** Tokens are kept and renewed five minutes before they end; AWS signs each request
    with its method, URL, headers and body, region and service told from the host.
- `chat.rs`:
  - **Logic:** `open` sends a chat request until it is answered or cannot be. `ProviderRun` is a
    provider model as the model of the Engine's own chat (`dispatch`, `dispatch_prepared`).
  - **Flow:** On a non-2xx answer, in order: pass on a refused call to a function not in
    `tools`, or send once more with a reminder; for Claude, an error that names `max_tokens`
    while it is above `SMALL_MAX_TOKENS` is sent again with that smaller budget, before any turn
    is dropped ("input length and `max_tokens` exceed context limit" often fits then;
    `a_smaller_answer_budget_is_tried_before_any_turn_is_dropped`); drop the oldest turn when the
    context is full (`room.drop_turns`). The refused call comes first because its body carries model output
    (`failed_generation`) and a tool name that may say "context"; a refused call never drops
    turns, also after its reminder (`a_refused_call_is_passed_on_before_any_turn_is_dropped` and
    `a_refused_call_without_a_readable_call_never_drops_turns` run `open` against a local port;
    `a_refusal_under_a_generic_code_never_drops_turns` fails when the guard is taken out).
    The call is read from JSON or from Llama's `<function=name>{...}</function>`
    (`a_llama_style_refused_call_is_read`). Then send again without thinking off when the
    model cannot stop thinking; leave out an optional field the provider refuses; wait and retry
    rate limits and busy answers. The stream is read on a spawned task; thinking is passed on as
    it comes (also with thinking off), and an answer with nothing in it is asked for once more.
- `stream.rs`:
  - **Logic:** `Decoder::read` turns one SSE `data:` line into `Read::Piece` (thinking, text, a
    call being written), `Read::Done`, `Read::Error` or `Read::Nothing`; `finish` gives the calls
    as `<tool_call>` blocks, usage and the stop reason.
  - **Flow:** Thinking from `reasoning_content`, `reasoning`, `reasoning_text`, `<think>` /
    `<thought>` text or Claude thinking blocks; calls in pieces (OpenAI, Groq) or whole (Gemini);
    usage in the last event, every event (Gemini) or `x_groq`. `sse_lines` keeps a character
    split across chunks whole.
- `errors.rs`:
  - **Logic:** `classify(status, body)` gives a `Failure` (Key, NoModel, RateLimited,
    TokenRateExceeded, Quota, ContextFull, Busy, Other). The code `insufficient_quota` (OpenAI's
    empty balance) is Quota on any status. On a 400 or 413 the body's own
    `error.code` / `error.type` decides first: `rate_limit_exceeded` is TokenRateExceeded (Groq's
    per-minute budget arrives as a 413 "Request too large for model ... on tokens per minute
    (TPM)", which the word `too large` used to make ContextFull, and a ContextFull answer drops the
    oldest turns: the next request lost its history), `context_length_exceeded` (OpenAI) and
    `exceed_context_size_error` (llama-server) are ContextFull, and with quota words
    `rate_limit_exceeded` is Quota; then the words of `error.message` followed by
    `error.metadata.raw`, where a proxy puts the upstream answer (OpenRouter: "Provider returned
    error" with the real cause in `raw`). A `raw` that is a JSON error, as a string or a value,
    gives only its own `error.code` / `error.type` and `error.message`; plain text in `raw` is
    read as the upstream message. A body that is itself the error (vLLM:
    `{"object":"error","message":...}`, FastAPI: `{"detail":...}`) gives its own message; a JSON body without a message
    gives no words, and only a body that is not JSON is read whole. No other field is read: `failed_generation`, `param`, details
    and links can hold model output or addresses with words such as "context" (a Groq refused
    call whose arguments named `src/context.rs` read as a full context and dropped turns). Words
    containing `://` are left out of every check. The words of a full context are "context
    length", "context window", "context size", "maximum context", "maximum number of tokens",
    "input token count", "context limit", "exceed(s) context" (Anthropic: "input length and
    `max_tokens` exceed context limit"), "context too long/large", or "too long", "too large", "maximum length",
    "reduce the length" together with "token", "prompt", "input" or "messages"; and they count
    only when every code of the error is generic (`invalid_request_error`, `bad_request`,
    `invalid_argument`, vLLM's `BadRequestError`, a status as text such as LiteLLM's `"400"`, or
    an empty type `None` / `null` / `error`): `invalid_function_parameters`,
    `string_above_max_length` or `tool_use_failed` name another cause. "retry in" and "please retry" mark a limit
    that passes, so Gemini's free tier ("exceeded your current quota ... Please retry in 37.4s")
    is a rate limit, not a quota, and its 37.4 s wait is waited (`retry.rs`). A 429 whose request alone is larger than the per-minute budget (OpenAI:
    "Request too large ... tokens per min (TPM)") is TokenRateExceeded, since waiting never lets
    it through. `classify` and `error_message` read the same body, so the message the person
    sees and the retry in `chat.rs` never disagree; the provider's words in the message are
    redacted, then cut at 400 characters (`DETAIL_CHARS`). Tested with real-shaped bodies in
    `provider_bodies_are_told_apart_by_their_code`,
    `the_message_and_the_retry_read_the_same_code`,
    `a_request_larger_than_the_per_minute_budget_is_not_retried_on_a_429`,
    `a_proxy_error_is_read_from_its_upstream_body`,
    `model_output_in_an_error_is_never_read_as_its_cause`,
    `a_full_context_is_told_by_its_words_and_not_by_a_name`,
    `a_body_that_is_itself_the_error_gives_its_message`,
    `a_free_tier_limit_that_says_retry_in_is_waited_for`,
    `the_providers_words_in_an_error_are_capped` and
    `insufficient_quota_alone_is_a_quota_on_any_status`; `error_message` and `send_error` write one sentence that names the
    provider and what to do; `refused_field`, `tool_call_refused`, `refused_calls`,
    `thinking_required` recognise refusals that `open` can fix.
- `retry.rs`:
  - **Logic:** `wait_after`: a rate limit waits the provider's `Retry-After` or the wait its
    message names (`retry_after_text`: "try again in 8.27s", Gemini's "Please retry in 37.4s" or
    `"retryDelay": "37s"`; units h, m, s, ms, as in "1m0s", "1h2m", "2 minutes" or "500 ms"; a number too large
    for a duration is no wait), else 4 s, then 8 s; a
    named wait up to 60 s (`LONGEST_WAIT`) is waited whole, a longer one (a limit per hour or
    per day) returns the error at once, since a shorter wait would only be refused again; a busy provider waits 1 s, then 3 s; at most 2 more tries.
    `wait_after_send_error`: a connection that did not open, or timed out, once more after 1 s.
    `EMPTY_ANSWER_TRIES` (1). `pause` ends early on cancel.
- `models.rs`:
  - **Logic:** `models` lists what `GET {base_url}/models` offers (a `data` or a `models` list);
    `test` sends one short request of the model's kind for `cluaiz provider test` /
    `providers.test`: chat, embedding (sent again with `input_type: "query"` when the model asks
    for it) or speech; a speech-to-text model is not sent anything, the answer says to test it with
    audio at `/v1/audio/transcriptions`.
- `media/` (`mod.rs`, `embeddings.rs`, `speech.rs`, `gemini_speech.rs`, `transcription.rs`):
  - **Logic:** `forward_embeddings`, `forward_speech`, `forward_transcription` send the OpenAI
    request to the provider and answer in the shape of the Engine's own route
    (`/v1/embeddings`, `/v1/audio/speech`, `/v1/audio/transcriptions`); streamed WAV gets its real
    sizes in the header.
  - **Gemini speech:** Gemini's OpenAI-compatible base has no speech route, so `gemini_speech.rs`
    sends a TTS model's request to the official `generateContent` endpoint instead. It does this only
    for the exact `https://generativelanguage.googleapis.com/v1beta[/openai]` base; any other URL
    (for example one from a catalogue) never receives the key this way.
    An answer without audio is a 502 that names Gemini's `finishReason` (or the prompt's
    `blockReason`), and a warning logs it with the first text part Gemini sent instead (at most 200
    characters; only response fields, never the key).
  - **Model records:** a listed model keeps its `kind` and catalogue `metadata` (inputs, outputs,
    price and similar). Metadata cannot change the upstream URL or the key. A model with no saved
    kind is returned with `kind: null`, not "chat", so a TTS model saved without a kind no longer
    shows up as a chat model. Cloud defaults for embeddings, TTS and STT (`MEDIA_SLOTS` in
    `engine/core/src/providers.rs`) must name a saved model whose kind matches.
- `tests/`:
  - **Logic:** Recorded SSE streams (`tests/fixtures/*.sse`: OpenAI, Groq, Gemini, Mistral,
    DeepSeek, OpenRouter, Claude, errors, empty answers) replayed through `Decoder`, plus request
    and history checks.

## Failure and recovery
- **Key refused (401/403):** not retried; the message names the provider and the key's source.
- **Model not served to this key (404):** not retried; the message says the list may show it
  anyway and points to `cluaiz provider models`.
- **Rate limit (429):** waited for (the provider's `Retry-After` or named wait), up to 2 more
  tries; a named wait past 60 s returns the error at once.
- **Quota or billing limit:** not retried; waiting does not help.
- **Busy (5xx, 529, "overloaded"):** up to 2 more tries, after 1 s and 3 s.
- **Connection not opened or timed out:** one more try after 1 s.
- **Timeout:** the message says the model may be busy or slow at that provider.
- **Context full:** the oldest turns are dropped (server chat) or the agent makes room itself.
- **Optional field refused, thinking off refused, `max_tokens` too high, call to an unlisted
  function:** the request is changed and sent again (see `chat.rs`).
- **Error inside the stream:** `[ERROR: …]` is sent as the last token; a stream that ends with
  nothing is asked for once more.
- **Cancel:** every wait and every stream read checks the cancel flag; dropping the response ends
  the request at the provider.

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| `mod.rs`: Declares the files, re-exports the API, picks the provider target a request names | One place decides whether a request goes to a provider, for every route. | not recorded |
| `compat.rs`: `Compat` holds one field per difference from the OpenAI format | A provider the Engine does not know still gets the plain OpenAI format; each quirk is read in exactly one place (`request.rs`, `history.rs` or `stream.rs`). | not recorded |
| `history.rs`: The Engine's conversation (with `<tool_call>` text) as OpenAI `messages` with `tool_calls` | Models reject call histories they did not write in their own form. | not recorded |
| `request.rs`: `chat_body` writes samplers, the answer limit, tools, the answer schema and thinking | One request builder, so both paths send identical requests. | not recorded |
| `anthropic.rs`: The Anthropic Messages request and its stream (Claude API, Bedrock, Vertex AI) | The format differs from OpenAI in every part; it is kept apart. | not recorded |
| `http.rs`: One shared `reqwest` client | The key goes only to the provider's own URL in its auth header, never into a log. | not recorded |
| `google.rs`: Sign-ins without a key | Vertex AI, Bedrock and Azure are used with the person's cloud login, not a pasted key. | not recorded |
| `chat.rs`: `open` sends a chat request until it is answered or cannot be | The caller gets either a stream or one clear error; every wait ends when the person cancels. | not recorded |
| `stream.rs`: `Decoder::read` turns one SSE `data:` line into `Read::Piece` (thinking, text, a call being written), `Read::Done`, `Read::Error` or `Read::Nothing` | Every provider's stream ends up in one form the Engine already handles. | not recorded |
| `errors.rs`: `classify(status, body)` gives a `Failure` (Key, NoModel, RateLimited, TokenRateExceeded, Quota, ContextFull, Busy, Other), the provider's error code before its words | The kind decides between retry, change and giving up; the text never holds the key (`redact`). | not recorded |

## Tests

The request builder's inline test checks the four forwarded fields in the OpenAI-format body.
Run it with `cargo test --release -p cluaiz-api --lib samplers_limit_and_the_requests_own_fields`.
The Anthropic Messages format has its own request body and does not accept OpenAI's `n` or
logprobs fields. The stream decoder reads the first choice of an OpenAI-format response; it does
not expose additional choices or token logprobs in the Engine response. A provider may reject a
field that its model does not support.

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| No recorded run against real providers | request shapes per provider are covered by unit tests only | a run with test keys, saved without the keys |
| Prompt cache hit seen live only on Gemini 2.5 Flash | 2026-12-10 (run 129 setup): `gemini-2.5-flash` on a free key, OpenAI form, second turn of the same agent conversation (5,878 prompt tokens): `prompt_tokens_details.cached_tokens` 2,032 in the Engine's usage. Earlier the same day `gemini-3.5-flash` and Groq `openai/gpt-oss-20b` reported no cached tokens for a 7,390-token prompt sent 3 times | a run with a paid Claude or OpenAI key: same chat 5+ steps, cached tokens above 0 from step 2 |
| Cache writes not counted | Claude prices `cache_creation_input_tokens` above plain input; they are in the prompt count but not apart | a `cache_creation_tokens` usage field if cost views need it |
