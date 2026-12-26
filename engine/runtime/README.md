<!-- name: engine/runtime
description: The runtime host: loads, shares and unloads models for chat, ONNX tasks and GGUF speech. -->

# Runtime host (`engine/runtime/`)

![EngineHost loads models into llama.cpp and ONNX Runtime and unloads idle speech and embedding models first when memory is short](../../docs/assets/engine/two-runtimes.png)

The host that loads, shares and unloads models: one chat model at a time, plus ONNX models (speech, vision,
embeddings) and GGUF speech models, each with its own owner. When memory is short it unloads idle speech and
embedding models first. Everything above `engine/` reaches a model only through this host.

## Speech admission and shared load transitions

![Requests wait in arrival order and run one at a time; one still waiting after 120 seconds gets HTTP 429](../../docs/assets/api/request-queue.png)

The API uses `SpeechHost` admission for both TTS backends; a request that overlaps a running one waits in line (arrival order, `SpeechHost::acquire`) and gets `speech_busy` only after `QUEUE_WAIT` (120 s). Preparation and backend-release workers keep a cloned lease if their caller disconnects, so prepared speech references do not accumulate behind an unbounded native queue. Chat/STT generation is independent. Only load decisions/allocations share `EngineHost::model_transition`, not all inference.

GGUF load identity includes relevant captured settings and backbone/projector path, size and mtime; CPU selection also disables operation/KV/projector GPU offload. ONNX TTS admission counts the complete installed package, with the same configurable media workspace/reserve policy. Live checks and estimates do not reserve OS memory or establish native peak usage.

`speech_plan.rs` composes the same complete-package host check with the existing tensor/KV `Planner`. Codec GPU weights/workspace are subtracted from the live device snapshot before planning the backbone; codec CPU is the next option. The selected backbone may use partial GPU layers independently of codec placement. Speech keeps its existing 4096 context, 512 batch and F16 KV. Explicit CPU stays CPU; explicit GPU overcommit is refused even though the generic manual planner permits it. Auto driver-load failure rechecks CPU admission before retrying. Logs show selected flags and estimated bytes; these are not measured allocations or a realtime promise. A retained owner changes placement after a relevant settings change or unload/reload, not merely because another application frees VRAM.

Switching to GGUF releases only an ONNX `text_to_speech` resident, preserving an STT/embedding resident. Switching to ONNX TTS releases the GGUF speech resident. Chat remains loaded. The voices API exposes independent languages, explicit/automatic language control, reference mode and coherent-input guidance without loading inference sessions.

## GGUF speech retention

```mermaid
graph LR
    Request["Text + authorized speaker PCM + options"] --> Worker["SpeechHost serialized blocking worker"]
    Worker --> Resident["Own GGUF backbone/projector, separate from chat and ONNX"]
    Resident --> Output["Complete WAV result"]
    Output --> Policy["Error/zero: release; positive minutes: expiry; omitted/-1: retain"]
    Policy --> Lease["Expiry checks request identity before unloading"]
```

`speech_host.rs` serializes generation and native destruction behind one mutex. Each request replaces the resident's lease identity, including requests for the same model, so an old timer cannot unload a newer request or replacement. Timers weakly reference the owner and do not extend the host lifetime. Positive minutes start after successful generation; failures and keep_alive0release the resident. The native handles stay on the blocking side. Reference source authorization/decoding happens in the shared API media path before dispatch. New native PCM deltas, after shared tempo, become bounded `AudioEvent::Chunk` WAV data URIs through the existing backpressured channel, followed by the complete encoded utterance. Nonstreaming consumers ignore parts and await completion. A closed receiver cancels queued work before load and active work at prompt/frame boundaries; native load and an individual native step remain non-preemptible. Earlier valid chunks can precede a later error; no successful final event is fabricated.

## Architecture

```mermaid
graph TD
    A["EngineHost"] -->|Prepares| B["cluaiz-plan::ExecutionPlan"]
    A -->|Spawns| C["TokenStream Channel"]
    A -->|Tracks| D["Active Model Context & Slot"]
    A --> S["NativeSession: paired model and lazy projector"]
    A --> O["OnnxHost: serialized audio / embedding task session"]
    O --> P["Selected package, captured provider settings, typed task"]
    P --> Q["PCM transcription or text synthesis"]
    R["Ordered prepared RGB / PCM request"] --> A
    I["API chat attachments"] --> J["MediaAdmission: before source decoding"]
    J -->|"permit retained by preparation, API context and worker"| R
    J -->|"another owner is active"| K["wait in line; media_busy only after QUEUE_WAIT (120 s)"]
    S --> T["Native media prefill then existing sampler loop"]
    E["Package input declarations and projector inventory"] --> F["media_support::resolve_support"]
    G["Wired inputs, validated model/projector pair, enabled attachment routes"] --> F
    F --> H["Available inputs with reasons and attachment formats"]
```

## Components

| Module | Responsibility |
|---|---|
| [`batch_host.rs`](src/batch_host.rs) | Shared steps on the host's side: with more than one slot loaded, a text request becomes a `Job` in the host's queue; the first one starts a scheduler thread that takes the session lock for one step at a time (the next token of every answer and a piece of one prompt; other work on the session waits at most one step) and ends after 500 ms without requests. Each request's text goes to its own stream. Its context report goes to the caller before the stream closes. The host also keeps last-generation fields for diagnostics. Media, continuations, unload, the benchmark and a request on an MTP model when nothing else runs, waits or runs alone (`Queue::alone`, which checks and claims the model under one lock; MTP drafts for one sequence) take `Gate` first: running requests finish, new ones wait, and they start when the gate is dropped. Not for shared steps: the saved session KV (restore and save), whose file describes the first slot only. Before 2026-12-07 the MTP check was `Queue::idle`, which did not count a request already running alone: in run 115 every MTP request saw "idle" and ran one after the other (59-64 t/s total at every load, no `[Batch]` line); now a request arriving while one runs alone queues and the waiting ones share steps without drafting (test `only_one_request_runs_alone_and_the_next_queues_for_shared_steps` in `llama-engine`, run 116). A request running alone holds the session lock to its end, so the reads a new request makes before it is queued no longer take that lock: `is_model_loaded`, `is_model_loaded_with_fingerprint` and the cached `get_thinking_tags` read the model path and fingerprint (set and cleared with the session, under its lock), and `model_description` and the template's thinking tags read copies made at load (a generation also holds the DNA lock to its end). Run 116 found this: with only the `Queue::alone` change, the other three of four MTP requests waited in `get_thinking_tags` until the first ended, and every one ran alone again. |
| [`host.rs`](src/host.rs) | Unified engine host for model preparation and streaming dispatch. The active context it reports is one slot's (`NativeLlama::n_ctx`); the load warning compares the plan with all slots together. |
| [`host_load.rs`](src/host_load.rs) | `EngineHost`'s load path (`load_model_inner`, `load_model_attempts`, the GPU peak and plan report), split from `host.rs` to keep it under 1,000 lines; same `impl EngineHost`, code unchanged. |
| [`host_dispatch.rs`](src/host_dispatch.rs) | `EngineHost::dispatch_request` and `dispatch_shared` (one request alone or in shared steps), split from `host.rs` the same way. |
| [`text_queue.rs`](src/text_queue.rs) | The text of one request between the model and its reader. The model's thread only appends; a task per request hands the pieces on. One thread serves every slot, so a wait for one client would stop the answers of all. The queue holds at most `serving.max_unread_bytes` (1 MiB, above the size of most whole answers); beyond that the request ends with its text and one error. Pieces are never merged, because the error is recognised as a piece of its own. Alternative not taken: pausing only the slot of the slow client, which keeps the slot busy for a client that may never read again. |
| [`runner/`](src/runner/README.md) | The chat model in a process of its own (`serving.isolate_models`): a crash of llama.cpp or the driver ends the requests on that model, not the server. `EngineHost` keeps its methods; loads, generations, counts and saves go there while such a process runs. |
| [`native_load.rs`](src/native_load.rs) | Synchronous translation of the chat execution plan into native model/context parameters. Slots: `serving.slots` becomes llama.cpp `n_seq_max` and the context is `ServingSettings::context_tokens` (the planned context, or `ctx_per_slot` times the slots); with the default of 1 slot the parameters are the same as before slots existed. After a chat load with a MoE cache it is the only caller of `NativeLlama::set_moe_prefetch` with the plan's `expert_prefetch_bytes` (the fork's setter needs the context, so it cannot be a context param); log line `📥 [MoE] Expert prefetch on: at most N MiB per MoE cache upload`. Off (no call) when the value is 0 or for embedding loads. For a chat plan that reads from disk it also asks `cluaiz_plan::load_prefetch::lazy_host_weights` and, when true, sets the fork's thread-local `llama_cluaiz_set_lazy_host_weights` right before `NativeLlama::load` and resets it right after (Auto off; `CLUAIZ_LAZY_HOST_WEIGHTS=on` for tests, run 61). |
| [`media_admission.rs`](src/media_admission.rs) | Per-host prepared-chat permit and owned preparation lifetime; separate from byte budgets and model planning. |
| [`media_generation.rs`](src/media_generation.rs) | Native prepared dispatch, retained admission and selected-package execution, as a child of the host. |
| [`media_support.rs`](src/media_support.rs) | Effective request input/attachment availability from declared capability, real assets and trusted backend evidence. |
| [`onnx_host.rs`](src/onnx_host.rs) | Selected ONNX audio package validation, serialized graph execution, typed chunk/result/error events and generation-scoped retention. |

## Media availability contract

- **Inputs:** `resolve_support` accepts package evidence, actually wired backend inputs, an optional trusted loaded model/projector pairing and enabled attachment routes. That pairing cannot be deserialized from a user request.
- **Planning:** `EngineHost::input_support` reads session/model state without waiting behind generation. A busy or different selected model remains unverified; another model's loaded encoder flags do not redefine this selected model's support. `media_support` adds attachment descriptors after releasing those locks, using the same resolver. The Chat planner presents one concise input contract and keeps the full internal evidence private.
- **Output:** intrinsic `inputs`, effective `available_inputs`, per-input `model_support`/`available`/`reason` and deduplicated usable attachment formats. Missing, ambiguous or incompatible assets, missing encoder, unwired dispatch and unverified pairing have distinct reasons.
- **Current route:** `CURRENT_NATIVE_CHAT_INPUTS` lists text/image/audio. `dispatch_prepared` owns decoded buffers through its blocking worker, checks the selected load fingerprint, probes package declarations and lazily loads the compatible projector before native generation. `dispatch_stream` retains the legacy text entry; API text uses `dispatch_chat_text` with selected-model identity and per-request cancellation.
- **Validation:** model and projector paths are canonicalized before comparing the trusted pairing, including Windows extended-path representation. Metadata alone never sets an image/audio input available. Unknown model capability is not promoted to support.
- **Scope:** the pure resolver reports availability; `EngineHost::media_support` supplies actual loaded encoder/pairing evidence. Decoder-library descriptors supply attachment extensions. Before lazy initialization, declared image/audio inputs can have `projector_pairing_unverified`; after initialization, reporting follows the loaded encoder. Shared media prepares document text/OCR and sampled video frames for these existing native chat routes. Sampled frames are image inputs, not intrinsic temporal-model support. General ONNX generative chat remains unwired.

## Request ownership and failure behavior

- **Model transitions:** one transition mutex serializes native load/unload allocations and publication; generation uses the paired session mutex. Requests queued after a selected-model/configuration change fail with an error instead of running on the new model. Native pointers are private to the session.
- **Lock order:** an ONNX, speech or embedding request takes its owner's lock first and the transition second, when it has to load. So whoever holds the transition never waits for an owner's lock. `EngineHost::other_models_resident` (asked by `learn_gpu_peak` and by a load into a model process) only tries the locks, and a busy owner counts as loaded: the GPU measurement is then left out and the next request makes it. Up to 0.3.0 it waited, and a call whose speech recognition loaded while its chat model was already there stopped all speech until a restart. A time limit on the wait was not taken: it would leave a pause in every such call. Tests: `beside_other_owners_tests` in `host.rs`. With real models and `serving.isolate_models` (run 187, Linux and Windows, no GPU): before, speech recognition, speech and chats at once stood still in the first round of 4 runs of 4; after, 0 of 60 rounds. Rerun: `test/cloud/runs/2026-12-27-run187-foreign-exceptions/scripts/hang.py`.

## ONNX audio ownership

- **Boundary:** `EngineHost.onnx.dispatch` receives `OnnxModel`, `AudioTask`, typed `AudioInput`, STT options, captured settings and keep-alive minutes. It uses the selected ONNX graph and never invokes llama text generation. Audio and chat have separate native owners.
- **Package identity:** declared asset paths must resolve inside the selected package. An explicit primary ONNX graph and its known required helper/external files must be present. The existing `PackageCapabilities` inventory is reused before a lease/native load and again when a queued request begins. Registry metadata, listed asset stamps, package snapshots, task and provider settings form the reuse key. This is cache invalidation, not cryptographic integrity; snapshot traversal has a depth ceiling and does not follow directory symlinks.
- **Concurrency:** one blocking worker holds the audio mutex through load and execution. Old sessions are dropped before replacement. Decoded input is retained by the queued request; it is not fetched again inside the ONNX backend. Model switches do not publish partially loaded sessions.
- **Retention:** zero unloads the audio owner after execution; null/-1 retain it until replacement. Positive minutes schedule expiry after completion. A key and monotonically increasing request generation must still match when the timer runs; old timers cannot unload a newer request's resident session. Execution errors discard the failed resident owner. A listener who left (`SpeechStopped`) is not a failure of the model, so an interrupted voice stays loaded for the next answer. An incomplete package rejected before the lease does not unload the existing valid resident.
- **Output:** `AudioEvent::Chunk` carries real incremental STT text or completed ONNX speech parts when supported by the selected family. `Completed` carries a transcript or the complete TTS WAV data URI. Native/model failures are errors; earlier speech parts may precede a terminal error.
- **Limits:** a dropped output consumer stops at a supported callback boundary; Kokoro, Piper and Audio8 stop at the next audio part, and the ONNX lock is free again there. Deep encoder interruption, cancellation latency inside one native step, process peak bounds, positive-GPU/other-OS execution and comprehensive multi-family quality remain unverified. Shared load admission coordinates decisions; it does not reserve all concurrent inference memory.

## Native request continuation and resource policy

- **Preparation admission:** Chat attachment requests acquire one per-host permit before model/media preparation. A second attachment request waits in line (arrival order, `MediaAdmission::acquire`) before reading/decoding its source, so waiting requests hold only their undecoded input, never decoded buffers; it receives `media_busy` only after `QUEUE_WAIT` (120 s). Run 26 (4 GB VPS) is why: refusing at once made 2 parallel embedding clients fail 94-99% of their requests. Plain text chat bypasses this permit. The API context, owned preparation task and native worker share its lifetime, including document-to-text dispatch and tool continuations. Disconnect does not release admission while detached decoding/native work still owns buffers. This is a concurrency bound, not a memory reservation or a capacity guarantee; ONNX/audio/embedding admission remains separate.
- **Media history:** each media turn re-evaluates its full typed input; text-only prefix history is cleared and no synthetic prefix cache is returned. The existing text sampler/prefill remains the single generation implementation. Oversized media context fails explicitly; whole-message auto fitting remains pending.
- **Cancellation:** every API request has its own stop flag, alone and in shared steps. Only a request without one (the CLI) listens to the process-wide `GLOBAL_CANCEL_SIGNAL`, which the CLI clears before each answer. `chat.cancel` once set that signal too, and shared steps read it for every request: with 2 slots, after one stop every later answer was empty until a restart. Not taken: clearing the signal when the next request starts, because it would still stop the other chats that run at that moment. A cancelled queued API request fails before encoding; an active request stops at callback/evaluation boundaries. Long native encode/decode operations have no newly certified immediate-abort latency.
- **Skip reasoning:** text, prepared attachments and tool continuations retain the same request-owned skip flag created before dispatch. The serialized worker binds it to `NativeSession` only for that generation and clears the binding on success or error. Another queued request keeps its own flag. The shared native token loop invokes the upstream reasoning sampler and continues the existing answer stream; skipping does not cancel or reload the model.
- **Budget:** `media_generation` derives retained input bytes from the prepared request instead of charging the entire configured ceiling. Projector file size remains the weight-estimate lower bound; `media.projector_workspace_bytes` remains a conservative non-zero workspace estimate. Before copying native bitmaps, the session checks additional conversion buffers against fresh free memory and the existing safety reserve. A decoded-size change does not change projector identity. An idle projector can be reclaimed under RAM pressure and admitted again without changing the loaded Chat model/plan. These checks are estimates, not OS reservations or measured native peaks; native driver allocation failure has no automatic CPU retry.
- **Observations:** optional shared processing reporters cross the serialized native worker separately from token strings. The shared source decoder reports reads/decodes; the native adapter reports actual encode slices and prefill batches. API observation queues are bounded and opt-in. The separate ONNX task transport has not been changed.
- **Delivery:** the worker sends its existing error token on failure. The API interprets it as an SSE error object or a non-success JSON response, clears stale generation telemetry and retains decoded media across tool continuation requests.

## GGUF embedding lease

- **Owner:** `embedding_host::EmbeddingHost` keeps a separate native embedding model/context, leaving chat KV and speech residency intact. It reuses `MediaAdmission`, the shared load-transition lock, live `Planner` feasibility and `host::native_load` parameter translation. Whole-sequence context/batch settings are captured by one helper shared with plan preview.
- **Identity:** selected entry, complete package asset snapshot and load-setting fingerprint determine reuse. This is a metadata identity check, not a cryptographic integrity guarantee.
- **Execution:** one blocking worker evaluates text batches in order, checks output bytes and preserves actual tokenizer counts. Dropping its async caller sets cancellation; the worker retains admission and stops between native operations. An in-flight load/evaluation is not preempted. Status probing uses a nonblocking lock.
- **Retention:** zero unloads after execution, negative-one retains until replacement, and positive minutes start after successful completion. Weak timers compare the latest request lease before unloading; an old timer cannot expire a newer lease. Failures release the embedding resident. Neither this owner nor its expiry timer unloads chat or speech.
- **Limits:** text-only compatible native sequence pooling; image requests remain ONNX. Unsupported native architectures and oversized sequences return errors. Admission/planning are estimates and concurrency bounds, not OS reservations or all-device memory/performance certification.

```mermaid
graph LR
    API["Validated GGUF text batch"] --> Permit["Embedding admission"]
    Permit --> Worker["Blocking embedding owner"]
    Worker --> Identity["Package and settings identity"]
    Identity --> Planner["Existing live planner and load parameters"]
    Planner --> Native["Owned native sequence embeddings"]
    Native --> Result["Shared vector and token result"]
    Worker --> Lease["Request identity and retention timer"]
```

## ONNX task lease

- **Owner:** `OnnxModel` validates the selected package/primary/assets. `OnnxHost::with_engine` is the single serialized load/reuse/replace/error/unload implementation shared by audio dispatch and embedding batches.
- **TTS provider recovery:** Before any audio part is emitted, an observed missing-cuDNN or DirectML operator failure can release the failed GPU session and retry the same package once on CPU, after fresh CPU admission. Once output starts, or the receiver closes, failure propagates without replaying the utterance from the start. The effective CPU owner retains the requested package/settings key, so a retained session does not retry the failed GPU on every utterance. Original settings are unchanged. CPU execution can be slower; unrecognized failures, STT and embedding execution do not retry.
- **Identity:** resident reuse includes declared asset/config stamps, task and captured provider settings. The existing generation guard protects newer requests from old positive keep-alive timers. This is cache identity, not cryptographic file integrity.
- **Embedding:** `embed` sends typed text/RGB to a blocking worker and returns actual vector/token results. Its byte and graph errors propagate to the API. Audio and embedding replace each other's ONNX resident task; neither calls chat unload. Simultaneously loaded chat/ONNX memory scheduling remains separate work.

## ONNX readiness ownership

- **Evidence:** the resident records successful native task, standalone input, package identity and captured provider settings. `readiness` returns only matching evidence and never accepts a client's readiness claim.
- **Resolver:** `media_support::resolve_onnx_support` combines it with graph declarations, known helper presence and common decoder formats. Auxiliary text is not a standalone image-graph text route; unknown/unimplemented task routes stay unavailable.
- **Invalidation:** failure/replacement/expiry/zero retention removes the resident; changed helpers/settings invalidate old readiness. Inspection never loads a session to manufacture readiness. First valid tasks may lazily initialize the owner.

## More files

- [`session_kv.rs`](src/session_kv.rs): a session's KV cache on disk (llama-server's `--slot-save-path`, managed per session). After an answer the KV goes into the session's own folder, `memory/sessions/<session>/kv/memory.kv`, with its media layout and a JSON record (`SessionKvRecord`), so deleting a chat deletes its KV; when the chat continues after another chat, a model reload or a restart, the KV is read back instead of processing the whole history again. A record carries the exact model, load key and KV type it was made with (`memory_key`), so another model or context never restores it. `usage()` reports the disk it takes (CEP `kv.status`).

  **Size of a save (checked on 2026-11-24, run 57).** The logged size is the sum of `<chat>.kv` and `<chat>.ckpt`. `<chat>.kv` is llama.cpp's `llama_state_seq_save_file` for sequence 0, the same data as llama-server's slot save: the attention KV of every position the chat fills plus, for a hybrid model, its recurrent state. `<chat>.ckpt` is the newest context checkpoint (`session.rs` `save_memory`), so a restored chat can restart before its last answer; a recurrent state cannot be rolled back token by token. The run 53 line "Saved chat run49-cache (92.8 MB)" is this size for a chat of 4,667 positions, not a tiny chat: about 3,700 of those tokens were the agent files of the checkout the test home sat in (`AGENTS.md`, `.agents/`), which the default workspace read because the home was inside that repository (run 57 measured 881 prompt tokens for the same request with the home outside it). The record in that home says `tokens 4667`, `bytes 97883404`; `.kv` 77,680,876 bytes, `.ckpt` 20,201,936 bytes. Qwen3.5-0.8B (GGUF header: 24 blocks, full attention every 4th, 2 KV heads of 256, linear-attention state 128 with 16 groups) with an F16 KV holds 6 × 2 × 256 × 2 × 2 = 12,288 bytes per position, so 4,667 positions are 57.3 MB, and the recurrent state is about 19 to 20 MB; 57.3 + 20.2 ≈ 77.7 MB is the `.kv`, and the checkpoint is the recurrent state once more. The size is intended. It grows with the positions and the KV type, and the recurrent part is fixed per model. Alternative not taken: dropping the checkpoint saves about 20 MB per chat for this model, but a hybrid model would then have to process the whole last turn again after a restore.
- [`embedding_host.rs`](src/embedding_host.rs): a GGUF embedding model kept loaded on its own, apart from the chat model, with the planner's load parameters (`capture_settings`). `acquire` waits in line for it (up to `QUEUE_WAIT`), `try_acquire` takes it only if free; `unload_idle` frees it when nothing uses it; `resident_model` says which one is loaded.
- [`media_room.rs`](src/media_room.rs): `MediaRoom`, the list of idle models of other kinds (ONNX, GGUF speech, GGUF embedding) that a model may free when memory is short for its load or request. A model in use is never freed (each owner frees only when its lock is free), and the chat model is never on the list.
- [`vram_use.rs`](src/vram_use.rs): what models really took on this machine's GPU (`cluaiz_plan::margin`), kept in `<home>/config/vram_margins.json` (`load`, `save`, `forget_model`, `free_gb`) so a restart plans with it on the first load.
- [`load_history.rs`](src/load_history.rs): every chat-model load, refused load, failed load and unload, one JSON line each in `<home>/config/load_history.jsonl` beside `vram_margins.json` (the newest 500): placement, VRAM planned and taken, llama.cpp attempts, why the first one failed, wall time, and why the load ran (`requested`, `remeasured`, `step_down`). Read with CEP [`models.load_history`](../../docs/api/cep/models/models/models.load_history.md). Ids, numbers and error text only, no chat content.
- [`load_events.rs`](src/load_events.rs): the live view of a load while it runs: started (with the plan), each step from `llama_engine::native::load_steps` (weights read in percent, a llama.cpp fallback, context, warmup), a retry in a smaller placement, how it ended, and unloads. A broadcast channel (`subscribe`); nobody listening costs nothing. The API makes them `models.load` task progress and Engine events (`model.load_started` … `model.unloaded`); the CLI draws them on its loading line.
  The synchronous llama.cpp load hands off its Tokio worker on the multithreaded daemon runtime, so
  the API can forward these events during loading. The same call retains the load guards until
  llama.cpp returns.

### Load retries

`EngineHost` loads the planned placement. When llama.cpp cannot load it for lack of memory (its error line says it could not allocate, or it gives no reason), `Planner::after_failed_load` records the miss and returns the next placement, which is loaded; at most three loads in all (`MAX_LOAD_ATTEMPTS` in `host.rs`), and each retry measures what it takes from the VRAM free right before it. After the first load the weight file is in the system's file cache, so a retry takes seconds, not the minute or more of a first read from a slow disk. llama.cpp's own fallbacks inside one load (fewer GPU layers, CPU only, without mmap or flash attention, in `engine/llama/src/native/core_load.rs`) still run inside an attempt and are shown as `fallback` steps. Any other failure (for example a drafter model that needs its main model: `dflash requires ctx_other to be set`) is not retried, since a smaller placement fails the same way. The error names every placement tried with llama.cpp's own last error line (`engine/llama/src/native/load_steps.rs`, `LoadFailure`). Every retry line, load event and the plan's explanation name the placement tried, with its GPU layers, `n_cpu_moe` and context (`placement_line` in `host.rs`).

## One model, one load key

`EngineHost::load_key` (`src/host.rs`) decides whether the loaded model can serve a request: the model path plus
the load-time settings. The path part is the file's canonical form without Windows' `\\?\` prefix
(`same_file_key`). Why: CEP `models.load` resolves the path (`\\?\C:\...` on Windows, symlinks resolved on Linux)
while a chat request sends the registry's spelling; with the raw string as the key, the first chat after
`models.load` unloaded the model and loaded it again (run 89: 34.8 s for an 8-token answer with 0.2.0, 7.2 s
and one load with the fix, MiniCPM-V 35B-A3B on the Windows laptop,
`test/cloud/runs/2026-12-02-run89-l4-qwen3-30b-moe-ssd/laptop/verify-*.server.log`). Alternative not taken:
passing the registry spelling from `models.load`; every caller would have to agree on one spelling.

## Tests

`a_job_stops_on_its_own_flag_and_only_a_job_without_one_on_ctrl_c` (`batch_host.rs`) covers the stop of shared steps.
`a_client_that_does_not_read_holds_up_no_other_slot`, `a_client_too_far_behind_gets_its_text_and_one_error` and
`a_stop_reaches_a_job_whose_text_nobody_reads` cover clients that stop reading. With a real model they are the cases
`slow_client`, `unread_answer` and `unread_limit` of [`runner_crash.py`](../../test/engine_regression/README.md#crashes-of-the-model-process).
With the blocking send in its place, these three cases and the three unit tests fail. The queue costs no time per token
(`runner_speed.py`, before and after, CPU, Qwen3 0.6B): 8.19 and 8.13 ms with 1 slot, 18.04 and 17.93 ms with 4 slots.

44 unit tests (`cargo test -p cluaiz-runtime --lib --no-default-features`, passed on Linux and Windows on 2026-12-25); no
`tests/` folder. `cluaiz-runtime` links both backends, so its tests build llama.cpp again. Every cloud run loads models through this crate (`test/benchmarks/`).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| A native crash in ONNX Runtime, cuDNN or a GGUF speech or embedding model ends the whole server | found on a Tesla T4 on 2026-10-28; one bad request takes every chat down. The chat model is covered by `serving.isolate_models` ([`src/runner/`](src/runner/README.md)), off by default | the same process for the other kinds of model, and a GPU run |
| Tests not in CI | native build | a CI job with the CPU backend |
