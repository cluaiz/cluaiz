<!-- name: engine/core
description: Shared configuration, paths, unit conversion and core contracts of the compute engine, including model asset manifests. -->

# Core settings and paths (`engine/core/`)

The shared base of the Engine: where settings and files live (`~/.cluaiz` or `CLUAIZ_HOME`), the settings
files and their defaults, unit conversion, and the data shapes other crates share. Every other engine crate
depends on it; it depends on no other engine crate.

`model_assets` describes required files of explicitly supported export manifests. Its data-owned selector, layout requirements, default precision and asset roles are shared by model discovery and native loading. The initial asset descriptor covers the Audio8 valid-prefix FP16 export; prompts, samplers and tensor execution remain backend-owned. Paths pass a shared lexical check plus canonical containment at filesystem consumers. This introduces no models/ONNX dependency cycle or GPU dependency in core.

## Architecture

```mermaid
graph TD
    A[EnvironmentManager] -->|Resolves paths| B[Paths / Config / Registries]
    C[Settings Snapshot] -->|Cached in RAM| D[ActiveUserSettings]
    E[Units] -->|Strict Conversions| F[Bytes / MiB / GiB]
    G[Contracts] -->|Trait Interfaces| H[UnifiedBackend / StreamingInference]
    I["Validated decoded media"] --> J["Shared RGB8 / PCM F32 buffers"]
    K["ChatEnvelope with ordered InputPart content"] --> L["Shared source / decoder preparation"]
    L --> M["Same ChatEnvelope options with PreparedPart buffers"]
    J --> M
    L --> N["Optional request-scoped processing observations"]
    M --> O["Native encoding and prefill observations"]
    O --> N
    N --> P["Bounded API progress events separate from answer tokens"]
```

## Components

![reasoning_effort as a share of the room: low 25%, medium 50%, high 75%, max the whole room; auto is 3 minutes at the measured speed, from 1,024 tokens up to high](../../docs/assets/api/thinking-budget.png)


| Module | Responsibility |
|---|---|
| [`env.rs`](src/env.rs) | Dynamic root discovery (Dev, Portable, Installed). Zero hardcoded paths. `default_workspace_dir` is `<home>/workspace`, the open folder before a client opens a project: empty, so file tools never see the session token, config or memory beside it. With no project open, what the agent remembers goes to its `.agents/memory/`. `is_unchosen_workspace` tells that folder and the home from a project (tested by `the_default_workspace_and_the_home_are_not_projects`). |
| [`agent_files.rs`](src/agent_files.rs) | `AgentFiles` (`config/agent_files.json`): which `CLUAIZ.md`, `AGENTS.md`, rules, skills and sources (saved websites and APIs) a chat gets, by place, skill and project; `for_chat` works it out for one chat. Its own file, read for every chat: an edit needs no restart and a mistake in it leaves `settings.json` alone |
| [`embeddings.rs`](src/embeddings.rs) | `EmbeddingSettings` (`embeddings` in `settings.json`): sources on/off and per-source model, chunking, queue mode and limits with small-machine values (`pace`), device, encoding, project files, search. `merged_with` merges a partial update (nested objects too) and `check` refuses bad values. Test: `defaults_are_safe_and_patches_merge_and_are_checked` |
| [`serving.rs`](src/serving.rs) | `ArtifactSettings` (`artifacts`: `keep_versions` 20, `max_file_mb` 25; 0 versions: no limit), `ServingSettings` (`serving`: `max_queued` 64, `per_org_max_queued` 16, `queue_timeout_seconds` 60, read by `api/src/handlers/chat/admission.rs`; `slots` 1 and `ctx_per_slot` 0, read when a model loads: llama.cpp `n_seq_max` and the context, `context_tokens`; `isolate_models` false, `crash_limit` 3 and `crash_pause_seconds` 60, read by `engine/runtime/src/runner/`; `max_unread_bytes` 1 MiB, read by `engine/runtime/src/text_queue.rs` when a request starts), `AuthSettings` (`auth`: `max_api_keys` 5, `oidc` issuer / audience / role_claim / jwks_cache_seconds 3600, read by `tokens.rs` and `api/src/auth_oidc.rs`; an OIDC issuer is https, or http on 127.0.0.1 / localhost; `key_storage` plain, `app_access` true, `rate_limit` off with `limits` [60 per 60 s] and `failed_auth_per_minute` 20, `access_log` denials, `alert_bad_keys_per_minute` 10, `alert_expiry_days` 7, read by `api/src/auth_guard.rs`; `invite_days` 7, read by `invites.rs`; `max_picture_kb` 200, read by `profile.rs`; every default keeps the behaviour from before) and `OpsSettings` (`ops`: `metrics_enabled` false, `usage_max_days` 366, `backup_dir`); `merged_with` for partial updates. Test: `serving_and_auth_patches_are_checked` |
| [`runtime_settings.rs`](src/runtime_settings.rs) | `SessionKvSettings` (`kv`: saved KV caches, disk and age limits) and `OnnxSettings` (`onnx`: ONNX Runtime session settings), re-exported by `settings.rs` |
| [`later.rs`](src/later.rs) | `Later`, `saved`, `write`: fields a later version added to a saved record. A record type keeps them in a flattened field; they are written only inside `saved`, which every store uses, so an API answer never shows a field this version does not know |
| [`voice.rs`](src/voice.rs) | `VoiceSettings` (`voice`): `max_calls` 32, `max_calls_per_user` 4, `lease_seconds` 120, `turn_seconds` 180, `think_mode` off, `reasoning_effort` auto, `max_spoken_characters` 4096, `remembered_jobs_per_user` 128, `remembered_jobs` 1024, `remember_jobs_seconds` 3600, `max_jobs_per_user` 4, `agents_per_kind` 1, `tool_reminders` 1, `job_seconds` 3600, `correct_effort` 256, `report_after_ms` 1500, `greet_after_ms` 1500 and `update_after_ms` 20000 (0 switches one off), `check_promises` true, `languages` none, `live_transcript` true with `live_transcript_every_ms` 200 and `live_transcript_load` 75, used by `api/src/voice/`. `merged_with` refuses an unknown key and a value outside its range, and names the range. The lease is at least 40 s because one `voice.events` request may wait 30 s. Requests are remembered for one hour at most, the lifetime of a background job. Test: `defaults_hold_and_patches_are_checked`. `thinking` answers for one organisation: its `OrgVoice` wins over the Engine's values, and off always comes with an effort of zero, so a model that cannot leave its thinking out closes it at once (`a_call_thinks_as_its_organisation_chose`) |
| [`settings.rs`](src/settings.rs) | In-memory cached active user settings. Eliminates repeated disk reads. Includes `delete: DeleteSettings` (`mode`: `"bin"` or `"permanent"`, default `"bin"`). Also the thinking budget rule (`ThinkingBudget::limit`): Low / Medium / High are shares of the room (`ThinkingPresets`); Auto is a ceiling of `AUTO_THINK_SECONDS` (180 s) at the model's measured decode speed, at least `AUTO_THINK_FLOOR` (1,024) and at most High's share, never Max. Why: llama.cpp, Gemini (`thinkingBudget: -1`) and Claude (adaptive thinking) let the model decide how long to think and only cap it; an engine cannot judge a question's difficulty without running a model, but it can stop a slow machine from thinking for an hour. Named levels also get a grace (`ThinkingLimit.grace`: a quarter of the budget, at most `THINK_GRACE_MAX` 500, inside the room) so thinking can close at a line end; a number and Max get none. Tests: `settings_tests.rs` (`thinking_budget_names_numbers_and_auto`). `OptimizationControl.expert_prefetch` (auto / on / off, default Auto) switches the llama.cpp fork's MoE expert prefetch; it is part of `load_fingerprint` because it is applied when the model loads, and an older `settings.json` without it loads as Auto (`expert_prefetch_defaults_to_auto_and_is_a_load_setting`). The decision is in `engine/plan` (`expert_prefetch.rs`). |
| [`delete.rs`](src/delete.rs) | The one deletion of files and folders: `delete_path` and `delete_with` (own permanent step, or a thing of another person), `check_bin` (for a caller that stops or unloads something first), `remove_permanent` (3 tries: Windows keeps a file locked for a moment), `DeleteMode`, `DeleteSettings`, `DeleteError`. The bin is reached with the `trash` crate 5.4.2 (MIT; the last version, its author ended the work on 2026-12-13, so a fault in it is fixed here). An explicit `Bin` that no bin takes is `NoBin` and deletes nothing; without a mode it goes permanently. **Windows:** `NoBin` is only `0x80270036`, `37`, `38` and `3A` (no bin on the drive, too large, too deep, not found); any other code is an error, so an unknown fault of the bin never becomes a permanent delete. **macOS:** `NSFileManager` through `objc2-foundation`, not through the crate: its default asks the Finder, which needs a permission, and its `NSFileManager` way drops the error code that says "no Trash on this volume". **Linux:** a bin counts only where a desktop is installed or a bin was used before; on a server nobody would empty it and the disk would never get free. On another disk than the home only the bin of that disk counts, because the crate would copy the thing into the home; whether it works is asked with `access`, not by the owner of the folder, which an NTFS or exFAT disk may show as root. |
| [`wire.rs`](src/wire.rs) | Reads the fixed words of a report (`stop`, `cause`, `unit`) back from JSON as `&'static str`, one copy each, for reports that come from a model process. |
| [`units.rs`](src/units.rs) | Strict `GiB`, `MiB`, `bytes` conversion functions. |
| [`contracts.rs`](src/contracts.rs) | Standard engine interfaces implemented by `llama` and `onnx`; shared finite L2 embedding normalization rejects empty, zero and non-finite output, and `InvalidEmbeddingInput` distinguishes input rejection from native failure. |
| [`media.rs`](src/media.rs) | Backend-neutral RGB8 and PCM F32 buffers with layout validation and shared immutable storage. |
| [`chat.rs`](src/chat.rs) | One message/envelope definition for text and typed content; generation settings survive content preparation. `ChatEnvelope.stop` carries the request's `stop` strings to the runtime (empty = none); `ChatEnvelope.logit_bias` carries OpenAI `logit_bias` as checked (token id, bias) pairs, written as `[[id, bias], ...]` and left out when empty. `Turn` says whose turn a request is (a call, a chat, a background job); the Engine writes it at the end of the envelope (`Turn::mark`), because a slot finds the chat it has read before by the start of that text. Existing token estimates/history trimming remain text-only. |
| [`media_limits.rs`](src/media_limits.rs) | Single definition of media byte ceilings, errors and default resource guards. |
| [`processing.rs`](src/processing.rs) | Optional request-scoped backend/transport-neutral stage observations, real work counts, cancellation and source-to-prepared attachment identity. Retains a terminal snapshot for bounded transports; does not infer percentages. |
| [`prompts.rs`](src/prompts.rs) | Managed prompts: every instruction the Engine itself sends to a model has an id and a default file in [`prompts/`](prompts/) (embedded at build time). `<CLUAIZ_HOME>/prompts/<id>.md` replaces one; replaced texts are kept in `prompts/history/<id>/` (last 20). `Store::native_records` and `Store::merge_native` read and write these files for `storage.copy`, bypassing the record store. `{{variable}}` is filled for the variables a prompt declares. CEP: `prompts.*`. |
| [`prompt_overrides.rs`](src/prompt_overrides.rs) | Callback contract and bounded stored record validation; included by prompts.rs so core has no agents/database dependency. `prompt_override_tests.rs` covers callback precedence, write/history/reset and failures. |
| [`providers.rs`](src/providers.rs) | `config/providers.json`: `Providers`, `Provider`, `ProviderModel`, `Compat`, `Target` (`<provider>/<model>`), `DEFAULT_CONTEXT` (32,768). A key comes from the environment variable in `api_key_env` (also read from `config/.env`), or `api_key` in the file; `redact` takes a key out of any message. The calls themselves are in `api/src/providers/`. |
| [`tool_calls.rs`](src/tool_calls.rs) | The one form of a tool call the Engine keeps in conversations and ledgers: a `<tool_call>` block with `{"name", "arguments"}` JSON (`OPEN`, `CLOSE`, `Call`). Builds the inline tool block for models without native tools (`tools_block`, `inline_tools`), converts calls to and from OpenAI messages for models whose template renders tools, and carries what a provider sent with a call (`PROVIDER_DATA`, such as Gemini's thought signature). A call the client runs itself carries only the fields its provider allows (`FieldPath` lists from the api crate's `Compat::client_call_fields`) out to the client (`client_tool_call`, under the Engine's id) and back from it (`client_call_data`: a string of at most `MAX_CLIENT_CALL_DATA` = 64 KiB without `<` or `>`). Before, a Gemini 3 call the client sent back lost its signature and Gemini answered 400 (run 165). A generated `call_N` id skips ids the conversation already uses. A field that is there but not carried is dropped with a warning naming the provider, its size and the reason, never the value; null or an empty string is dropped without one. |
| [`grammar.rs`](src/grammar.rs) | GBNF text helpers for "a tool call OR JSON matching the response schema": `rule_names`, `prefix_rules`, `triggers_allow_merge` and `answer_or_tool_call`, which joins llama.cpp's strict schema grammar and its lazy tool-call grammar (the tool rules prefixed `call-`, the schema's `response-format` rule given the call root as a second alternative). Names follow llama-grammar.cpp (`is_word_char`: letters, digits, `-`); strings, classes, tokens, counts and comments are copied unchanged. Pure text, no llama.cpp. Used by the opt-in `CLUAIZ_JSON_TOOLS_GRAMMAR` path in `engine/llama` (not yet measured). Tests: `cargo test -p cluaiz-core --lib -- grammar::tests` (not run yet). |
| [`live.rs`](src/live.rs) | What the running generation is doing, for a terminal that shows progress while nothing is printed: tokens so far (`start`, `token`, `tokens`) and the tool call being written (`set_call`, `call`). |
| [`model_assets.rs`](src/model_assets.rs) (+ `model_assets/`) | Required files of explicitly supported export manifests (`AssetContract`, `PackageAssets`) and `safe_asset_path`, the shared lexical path check. Metadata evidence, not proof that a graph runs. |
| [`settings_tests.rs`](src/settings_tests.rs) | Settings tests include the beta naming contract. Run cargo test -p cluaiz-core beta_settings_reject_retired_spellings to check lowercase values and the single names for context size and GPU layers. |

## Decoded media contract

- **Image:** `DecodedImage::new` accepts non-zero width/height and exactly `width * height * 3` packed RGB8 bytes. Dimension multiplication is checked for overflow.
- **Audio:** `DecodedAudio::new` accepts a non-zero sample rate/channel count and finite, non-empty interleaved PCM F32 samples forming whole frames. It preserves amplitude and sample rate.
- **Ownership:** cloning either value shares its immutable `Arc` buffer. Accessors borrow samples/pixels; no backend owns a second copy just to read them.
- **Failure:** invalid layout returns `MediaBufferError` before backend execution. File-size and decode-allocation budgets belong to the decoding layer, before constructing these buffers.
- **Scope:** these types validate already-decoded data. File decoding, resampling, projector execution and API media delivery are separate implementation steps; this module does not establish end-to-end media inference.
- **Configuration:** `ActiveUserSettings.media` holds `MediaSettings`: shared `limits`, non-zero `http_timeout_ms` and non-zero `projector_workspace_bytes`. Workspace defaults to 1 GiB as a configurable preflight estimate, not a measured native peak or OS reservation. Existing settings files without this section/field load defaults. Imports use the defining core modules directly.

## Typed request contract

- **Shared shape:** `ChatMessage<Content = String>` and `ChatEnvelope<Content = String>` keep the existing text defaults and JSON keys. `ChatMessage::new`, its text token estimate, history trimming and `ChatEnvelope::to_prompt` retain their text behavior.
- **Input:** `media::InputPart<Source = String>` distinguishes ordered text, image, audio, document and video parts. Serde uses a strict `type` tag plus `text` or `source`; unknown types/fields reject. The generic source can hold a resolved owner inside a preparation layer without making core depend on media/HTTP/filesystem libraries.
- **Prepared:** `media::PreparedPart` has text, validated RGB8 image or validated interleaved PCM F32 audio. It is not serialized into a prompt; typed envelopes have no legacy `to_prompt` method. Document/video providers do not yet produce prepared parts.
- **Conversion:** `ChatEnvelope::try_map_messages` awaits one message transformation and retains samplers, thinking settings, budget message, template kwargs, grammar, response format, optional tool schemas, `tool_choice`, `stop` and `logit_bias`. `tools: None` and `tool_choice: None` are omitted from legacy prompt JSON. `tool_choice` is llama.cpp's form (`"none"` or `"required"`; None = auto; the API turns a named function into `"required"` with `tools` cut to it); it is a struct field, not a JSON patch, so an image or audio request keeps it like `tools` (since 2026-11-24).
- **Answer constraint:** `OutputConstraint::from_request` reads `grammar` (wins) and `response_format`. An absent or empty schema (`json_object` without `schema`, or `"schema": {}`) means any object, as llama-server (`server-common.cpp`, "an absent or empty schema means any object"); llama.cpp's template layer builds no grammar for `{}`. Unit test `output_constraints_follow_llama_server` (run 2026-11-24: `cargo test -p cluaiz-core --lib -- chat::tests`, 11 passed). Typed-to-text model preparation retains provided schemas too. Any preparation error is returned; no empty/default success envelope is substituted.
- **Accounting:** `PreparedPart::retained_bytes` counts text allocation capacity or decoded RGB/PCM bytes; `modality` reuses `contracts::Modality`. This is content accounting, not a media token estimate or total-process memory limit.
- **Execution boundary:** `cluaiz_media::request::prepare_chat` consumes these contracts. Chat API image/audio parts now reach the paired native runtime through this typed form. CLI legacy text remains supported; typed ONNX/document/video delivery and broader acceptance remain separate phases.

## Build step and version

[`build.rs`](build.rs): the Engine's version has one home, the root `Cargo.toml` (`[workspace.package] version` and `[workspace.metadata.cluaiz] channel`: `pre-release`, `alpha`, `beta` or `stable`). The build step reads it (or `CLUAIZ_RELEASE_VERSION` in a release build) into `cluaiz_core::VERSION` and `cluaiz_core::CHANNEL`, which `cluaiz --version`, `system.info`, `/health`, the update check and user agents read.

## Tests

Prompt storage has an `OverrideStore` callback registered with `set_override_store`;
core does not depend on agents or a database crate. `Store::get_checked` returns
primary read errors. A database with no override selects the embedded default,
never a stale local override. Native selection retains handwritten files and the
existing modification-time cache. Rendering keeps its existing logged default
on read failure. The callback record carries optional current text and replaced
texts together. Set/reset hold one operation lock across reading, archiving,
native writes and saving the callback record. Database-selected history comes
from that record, including texts replaced in another home. Reset clears current
text but retains history; at most 20 replacements remain. Native files are still
written. A callback save error is returned after the native write, so callers
must treat it as a partial write, not a transaction. Read failure happens before
changing the native override. Strict list/get/history preserve primary errors.

On 2026-12-09, `cargo test --release -p cluaiz-core` passed 72 tests (0.08s),
including six managed-prompt tests. `cargo build -p cmd` passed in 2m46s.
`cargo clippy -p cluaiz-core -- -D warnings` stops at the unchanged
`units.rs:39` manual-is-multiple-of lint. See the prompt read-hook case in
[the storage benchmark](../../test/benchmarks/memory-and-storage.md).

The write/history follow-up passed `cargo test --release -p cluaiz-core`:
75 passed, 0 failed (0.27s); `cargo build -p cmd` passed in2m07s. Tests include
primary history across replacements/reset, the20-entry cap, read failures before
native mutation and callback save errors after native mutation. Literal Markdown
front matter is preserved using the same outer file wrapper as normal writes.
Its regression failed before the wrapper fix and passed in the final suite.

After adding shared stored-record validation, the final release core suite passed
76 tests, failed0 (0.83s), including boundary checks against the same prompt and
history limits used by writes. Agents supplies the registered record adapter.

`cargo test -p cluaiz-core` on 2026-11-22 (Windows 11): 59 passed (settings, thinking budget, managed prompts,
media buffers, tool-call form, providers).

## Decisions
| Decision | Why | Alternative not taken |
|---|---|---|
| Settings cached in memory (`Settings::current`) | every request reads settings; a file read per request is wasted work | read `settings.json` each time |
| Every instruction the Engine sends a model is a managed prompt with an id | a user can read and replace each one (`<home>/prompts/<id>.md`), and no prompt text hides in code | string literals in handlers |
| `core` depends on no other engine crate | every crate uses it; a dependency back would make a cycle | shared types in the backends |

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| Results are matched to calls by position (`openai_messages_for`: each `tool` message answers the next waiting call), not by the client's `tool_call_id` | a client that sends results in another order than its calls gets each result under the wrong call | match a `tool` message by its `tool_call_id` when the client sends one |
| Native prompt history parity when copying stores | Preserve all text and history on an explicit store copy | Database parity storage.copy work |
