<!-- name: engine/runtime/src/runner
description: The chat model in a process of its own, so that a crash of llama.cpp or the graphics driver does not end the server. -->

# Model process (`engine/runtime/src/runner/`)

llama.cpp, the CUDA libraries and the graphics driver call `abort()` when something fatal happens. No Rust code
can catch that: the whole program ends. With `serving.isolate_models` on, `cluaiz serve` runs the chat model in a
child process (`cluaiz runner`, a hidden command of the same program). When that process ends, the requests on that
model get one error each and the server goes on; the next request starts a new process and loads the model again.

**Requests that share the slots of the model fail together.** With `serving.slots` 4 and four running answers, one
crash ends all four: they share one context and one `llama_decode`. Requests on other models, calls and tasks go on.

The setting is off by default. It is read when a model loads, so a loaded model stays where it is.

```mermaid
graph LR
    API["API handlers"] --> Front["EngineHost of the server<br/>copy of plan, path, settings, reports"]
    Front -->|"load, generate, stop, credit (stdin)"| Child["cluaiz runner<br/>a whole EngineHost with the model"]
    Child -->|"text, reports, load notices (private copy of stdout)"| Front
    Front --> Other["speech, transcription, embeddings<br/>(still in the server)"]
```

## Files

| File | What it does |
|---|---|
| [`mod.rs`](mod.rs) | `Slot` (the one model process of a host), what `EngineHost` sends there, the copy it shows (`Shown`), the crash limit |
| [`client.rs`](client.rs) | The server's end: a thread that starts the process, reads and sees it end; a thread that writes; a task per request |
| [`child.rs`](child.rs) | The model process: reads messages, runs its `EngineHost`, sends text as fast as the client takes it |
| [`protocol.rs`](protocol.rs) | The messages. Both ends are the same program and version (`Hello`), so they may change in any release |
| [`frame.rs`](frame.rs) | Length-prefixed JSON, with raw pixels and samples after it |
| [`process.rs`](process.rs) | Start, end with the server (Linux, Windows), the private copies of the pipes, no crash dialog on Windows |
| [`../fault.rs`](../fault.rs) | Crashes on demand for the tests, in debug builds only |

## Decisions

| Decision | Why | Alternative not taken |
|---|---|---|
| The whole `EngineHost` runs in the child | slots, prompt cache, saved KV, MTP, planner and media stay one piece of code for both modes | splitting `EngineHost` call by call; llama-server as the child (it lacks the Engine's own steps) |
| Pipes of the child's standard input and output | nothing to find or connect to for another program: no port, no file, no token | a local TCP port, a named socket |
| The child keeps private copies of both pipes; its standard output then goes to the error output and its standard input is empty (`take_pipes`) | a `printf` in a native library would otherwise land inside a message, and on Windows a library that looks at the input waits as long as the read of the next message | searching for the next good message |
| On Windows the child switches off the crash dialog and the crash report (`crash_quietly`) | the report held the dead process, its memory and its client for 1.6 to 1.9 s; without it the error comes after about 0.2 s | leaving it on: the server's log and `load_history.jsonl` already name the crash |
| A damaged, cut or oversized message ends the process | the state after it is unknown; a restart is safe | skipping it |
| Text only against credit (`WINDOW`, 128 pieces); the rest waits in the child, in the [`TextQueue`](../text_queue.rs) of the request, up to `serving.max_unread_bytes` | a client that does not read must not block the model, nor the pipe for Stop and other messages, and one limit holds for both modes | text without limit through the pipe; blocking the pipe |
| The server alone writes `vram_margins.json` and `load_history.jsonl`; the child reports to it | two writers would lose each other's entries | a merge on write |
| The thread that starts the child also reads from it until it ends | Linux sends the death signal when the starting **thread** ends, not the process | starting it from a tokio worker, whose threads come and go |
| The child ends with `_exit` | exit handlers of GPU libraries can hang while another thread computes | `exit` |
| After `crash_limit` (3) crashes without a finished answer between them, the model waits `crash_pause_seconds` (60), then gets one more try | a file that always crashes must not load again and again | no limit (`crash_limit` 0) |

## Failure and recovery

| What happens | What the client sees |
|---|---|
| Crash or kill during a load, a prompt or an answer | one error: "The model process ended while this request ran (signal: 6 …)"; the next request loads the model |
| llama.cpp's own message | in the server log and in `load_history.jsonl` (outcome `failed`), not in the answer |
| Crash after crash | "ended 3 times in a row … not started again for N s" |
| The server is killed (Windows: also by the Task Manager or the job of the App) | the kernel ends the child (Linux: parent-death signal, Windows: job object); everywhere the closed pipe ends it |
| The model is unloaded while a client is behind with a finished answer | the client gets the rest: the child ends when all have their text, when nobody took any for 2 s, or after 10 s; what is left then ends with "The model was unloaded while this request ran" |
| Ctrl+C | the child is in its own process group (Windows: it has no console): the running answer ends first, then the child |
| The program file was replaced by another version | a load is refused with "restart the server" |

After a crash the prompt cache in memory is gone, so the next request reads its prompt again. A saved session KV
on disk is used again.

## Tests

Without a model: `cargo test -p cluaiz-runtime --lib runner` (13 tests: messages cut at every byte, stray prints,
wrong lengths, a message that never ends, the text window, Stop with a client that does not read, an unload
while a client is behind, versions, the crash limit).

With a model, on Linux and Windows: [`runner_crash.py`](../../../../test/engine_regression/README.md#crashes-of-the-model-process),
23 cases on Linux and 24 on Windows (`app_start` is one more); all passed on both on 2026-12-25. The machines: Linux with 16 vCPU and no GPU (Qwen3 0.6B Q4_K_M), Linux with an
NVIDIA L4 (Qwen3 1.7B Q8_0, before the cases `abort_load`, `fault_mid`, `unread_answer`, `unread_limit`, `own_timings` and `unload_unread` existed), and Windows Server 2022 with 8 vCPU
and no GPU (Qwen3 1.7B Q4_K_M), there with the program and the home below a folder with a space, an umlaut and Hindi
letters in its name.

| | `isolate_models` on | off |
|---|---|---|
| 12 crash and kill cases | the server lives, one error per request, the next request works | the server is gone in every one |
| 20 crashes in a row, Linux | server 108 to 109 MB, 20 threads, 13 files | the first one ends the server |
| 20 crashes in a row, Windows | server 53 to 56 MB, 15 threads, 245 to 247 handles | the first one ends the server |
| 20 crashes in a row, L4 | server 292 to 294 MB, same threads and files, 4092 MiB on the card before and after | the first one ends the server |
| A client that stops reading (`slow_client`, `unread_answer`, `unread_limit`) | the other slot: 22.3 ms per token beside a client that reads and beside one that does not (Windows: 73.1 and 71.8 ms); Stop frees the slot; an unread answer of 1500 tokens is finished and then read in full; beyond `max_unread_bytes` one error | the same: 22.2 and 22.1 ms (Windows: 69.7 and 64.0 ms) |

On Windows also: the model process is gone 126 ms after a killed server, the program file can be replaced after every
case, and no window opens when the Engine starts as the App starts it and the model crashes. An abort of llama.cpp ends
the child with code 3 and starts no crash report. Rust's own abort and a broken stack cannot be caught in the process:
Windows still starts `WerFault.exe` for them, and the error comes after 0.2 s all the same.

GPU memory, `runner_gpu.sh`: the server holds none with the model in its own process (the model process 4084 MiB,
the same as the server without it), so there is no second CUDA context. After `kill -9` the memory is
free again within 88 ms.

Speed, `runner_speed.py`, time per token against the model inside the server (median of 20 to 80 paired
rounds):

| | 1 slot | 4 slots |
|---|---|---|
| CPU, Qwen3 0.6B | 8.21 to 8.27 ms (+0.7 %) | 17.44 to 17.67 ms (+1.3 %) |
| L4, Qwen3 1.7B | 8.80 to 8.82 ms (+0.1 %) | 11.66 ms (0.0 %) |
| Windows CPU, Qwen3 1.7B | 29.8 to 30.6 ms (+2.0 % and +2.7 % in two servers of each kind) | 71.3 to 71.0 ms (-0.6 %, within the noise) |

The first token comes 1 to 6 ms later with 1 slot. With 4 slots on Windows it came 40 ms later (625 to 665 ms, 20 rounds).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| ONNX speech, transcription and embeddings run in the server | an abort of ONNX Runtime or cuDNN still ends it | the same messages for `OnnxHost`, in a process of their own |
| GGUF speech and embedding models run in the server | the same, for llama.cpp | the same for `SpeechHost` and `EmbeddingHost` |
| The cost with 1 slot on Windows | 0.7 to 0.9 ms per token on a CPU, above the target of 2 %; if it is a fixed time and not a share, it weighs more on a fast GPU | the same comparison with a smaller model and on a GPU |
| Windows with an NVIDIA GPU | the Windows runs had no GPU; a driver there can fail in other ways | `runner_crash.py` and `runner_speed.py` on such a machine |
| The App's window on a real desktop | the window check ran in a session without a desktop: it sees windows that open, not a flash on a screen | one start of the App on Windows with the setting on |
| macOS runs | only the closed pipe ends the child there | `runner_system.py` reads `/proc` or calls Win32; a part for macOS |
| A real CUDA error in the middle of an answer | tested with `ggml_abort` and `kill -9` on a GPU; a full card did not make one | a way to cause one |
| A client that stops reading keeps its turn | the slot of the model is free, but the turn counts against `serving.slots` in `api/src/handlers/chat/admission.rs` until the client reads on or leaves; with 1 slot other chats get `busy` meanwhile | an end for a connection that takes nothing for a set time |
