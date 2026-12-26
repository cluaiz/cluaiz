# Run 187: exceptions of llama.cpp and the lock circle, before and after, on Linux and Windows

2026-12-27. Branch `fix/foreign-exception-abort`, eight fixes and one docs commit on 96dc2e84 (main), and three commits made in this run.

| Name | Commit | What it is |
|---|---|---|
| before | 96dc2e84 | main, without the branch |
| came | 88842b63 | the branch as it was before this run |
| fixed | e3de14cb | with `fe2d6ee4` and `e3de14cb` of this run |

- Linux: `cluaiz-mu-cpu`, 4 logical processors. Windows: `cluaiz-win-build`, Windows Server 2022, 8 logical processors. Neither has a GPU.
- Build: `cargo build --release --locked -p cmd --no-default-features`, link time optimisation off, 16 codegen units. This is not the release profile.
- Homes of their own, port 8011. The scripts were written as run 186 and moved to 187 because that number was taken, so their folders are called `r186`.
- `raw/earlier/` is what the branch's previous session left without a summary (at fcba8598 and 88842b63).

## Faults found in this run

| Fault in the branch as it came | Fix |
|---|---|
| **An exception still ended the process when llama.cpp threw while waiting for a decode.** On a GPU `llama_decode` only hands the work over. Vulkan reports a lost device from the wait (`ggml_vk_wait_for_fence`), and that wait is in `llama_synchronize`, `llama_get_logits_ith`, `llama_get_embeddings_*` and `llama_memory_clear`. Only `llama_decode` and `llama_encode` had a guard. | fe2d6ee4 |
| **A decode that failed in the middle of an answer gave a 200 with half an answer** ("The capital of"). The client could not see that it was cut off. Named as open in run 183. | e3de14cb: a 500 with the reason |
| `docs/api/cep/openrpc.json` did not match the running server (`languages` of `voice.start`, new fields of a job). It came from commits already on main. | ffed1f88, written by `generate_openrpc.py --write` |

## Tests

At e3de14cb. All commands ended with exit code 0.

| Tests | Linux: passed, failed, ignored | Windows: passed, failed, ignored |
|---|---|---|
| `llama-engine` | 57, 0, 5 | 57, 0, 5 |
| `cluaiz-runtime` | 48, 0, 0 | 48, 0, 0 |
| `cluaiz-api` | 433, 0, 20 | 433, 0, 20 |
| crates above it (`cmd`, automation host) | 83, 0, 1 | 84, 0, 1 |
| crates of the GitHub job "Rust tests" | 476, 0, 15 | 475, 0, 15 |
| CEP | 42, 0, 0 | 42, 0, 0 |
| `test-wave-b` | 28, 0, 0 | 29, 0, 1 |
| **Together** | **1167, 0, 41** | **1168, 0, 42** |

Without the lock fix its three tests fail after 60 s (`raw/earlier/without-fix-1.log`). Without the guard of the media calls the test process aborts (`without-fix-2.log`).

## llama.cpp made to throw

`throw_check.py`: one function of the library throws once while a request runs, then the same request is sent again. Ten cases (chat, tool call, image), three times each. Linux: Qwen3.5-0.8B; Windows: Qwen3.5-2B; Q4_K_M.

| | Linux: process ended | Windows: process ended |
|---|---|---|
| before | 30 of 30 | 18 of 18 |
| came | 9 of 30 | 7 of 24 |
| fixed | 0 of 30, next request right 30 of 30 | 0 of 27, next request right 30 of 30 |

- On Windows the first number counts `Rust cannot catch foreign exceptions` in the server log and the second the throws. A dying process is seen late there, so the script put some ends on the following request; that request then found no server and nothing was thrown in it. This is why `throw-before.txt` and `throw-came.txt` show fewer ends, and requests with status 200 and an empty text.
- `llama_get_logits_ith` during a plain chat throws only on Linux: on Windows the sampler calls it inside `llama.dll`, where the stand-in library is not in between.
- With the fixes a throw in the prompt is tried again and the whole answer comes (200). In the middle of an answer the request gets a 500: `The answer was stopped: llama.cpp could not compute its next token (code -100)`.

Linux only, came against fixed:

| Case | came: process ended | fixed: process ended |
|---|---|---|
| MTP (Qwen3.5-2B-MTP), 9 throws | 6 | 0 |
| Four slots, 6 throws | 3 | 0 |
| Embedding (nomic-embed-text-v1.5), 6 throws | 6 | 0 |

The media calls alone, earlier session: before their guard 12 of 12 ended the process, after it 0 of 12 (`raw/earlier/media-*.txt`).

## Speech, recognition and chat at once

`hang.py`: the chat model stays loaded in a process of its own (`serving.isolate_models`) while Whisper and Kokoro load and chats come in. No answer in 60 s counts as a hang.

| | Linux | Windows |
|---|---|---|
| before | hang in the first round, 3 runs of 3 | hang in the first round, 1 run of 1 |
| fixed | 0 in 40 rounds | 0 in 20 rounds |

The process lived through the hang, and it answered again once the waiting clients had given up. `hang-before.txt` and `hang-fixed.txt` of Linux are a first try with a recording the recognition refused (400), so only speech and chat took part: 1 hang in 3 rounds before, 0 in 20 after. `hang2-*` are the runs in the table.

## Grammar and tool calls, Qwen3.5-2B

`check.py`; the cases are those of runs 181 and 183.

| Case | Linux | Windows |
|---|---|---|
| before: call opened in the thinking, and a grammar with no token left | process ended 5 of 5 | process ended 3 of 3 that reached a server (the other 2 found it down) |
| fixed: process ends | 0 | 0 |
| fixed: call opened in the thinking, right | 10 of 10, streamed 3 of 3 | 10 of 10, streamed 3 of 3 |
| fixed: grammar with no token left, error 500 | 3 of 3 | 3 of 3 |
| fixed: end token in the closing text, process lives | 4 of 4 | 4 of 4 |
| fixed: normal call, budget, chat, no thinking, several turns, tool result | 22 of 22 | 22 of 22 |
| fixed: four slots | 40 of 40 | 40 of 40 |

## Not tested, open

- No GPU and no really lost device: the library was made to throw. A lost device is not repaired; the model has to be loaded again.
- macOS. The release profile. Real Gemma 4 and DeepSeek models. On Windows: MTP, four slots and embeddings with a throwing library.
- `fe2d6ee4` has no unit test: without a device that fails there is nothing in the tree that throws there. Its proof is the throwing library.
- The speech generator for GGUF models has the new guards, but was not made to throw.
- `54d1fdcb` (a grammar that refuses the replayed end tag) has a unit test only; no request that reaches it is known.
- Open from run 183: a budget that ends inside a call tag of several tokens cuts the tag (DeepSeek), and DeepSeek without tools may not show text written after such a tag in its thinking.
- With Qwen3.5-0.8B, `tool_choice: required` and thinking off, the answer was sometimes text instead of a call, before the branch as well. Not looked into.
