# Run 109 (2026-12-06): Qwen3.5 tool calls read by llama.cpp's parser

GCP `e2-standard-8` (8 vCPU, 32 GB), Ubuntu 24.04, release CPU build (`--no-default-features`).
A = commit e063491b with llama.cpp fork 066fed9d (upstream b13004 merge). B = A plus the fix below
(`engine/llama/src/ffi/chat_bridge.cpp`, `ffi/chat.rs`, `native/stream/output.rs`) and the
`config.get` field `engine.max_attachment_bytes`. Isolated home `~/homes/g6`, port 8011.

## The bug

Run 107 found that Qwen3.5 and Qwen4 tool calls came back as text, not as calls. The model wrote a correct
call (`<tool_call>\n<function=get_weather>\n<parameter=city>\nParis\n</parameter>\n</function>\n</tool_call>`)
but the Engine's parser returned 0 calls. llama-server of the same fork (`--jinja`, same request) returned the call with
`finish_reason: tool_calls`; its reply was not kept. `first-attempt/tools_b.out` is the first B pass,
which ran a stale bridge (see Lessons) and still gave 0/5 for Qwen3.5.

Cause: since b13004, llama.cpp's PEG chat parser matches a template's special tokens (Qwen3.5's
`<tool_call>` is token 248058) by token id (`common_chat_input`: text plus one token per byte). The
Engine passed text only, so no byte had a token and the tag never matched. Qwen3 was not affected:
its calls still parsed 5/5 with text only (table below).

Fix (general, no model names): the stream keeps the token of each generated piece (`TokenSpans`) and
passes it with the text. The bridge builds `common_chat_input` piece by piece, as llama-server's
`common_chat_session` does, and tokenizes the template's generation prompt with the model's vocabulary.

`first-attempt/probe2.cpp` calls the Engine's bridge directly on the same output: 1 call with tokens,
0 calls with text only. `first-attempt/probe.cpp` shows that llama.cpp's parser and llama-server's
session both read the call when they get the tokens.

## Results (`results/`)

| Test | A | B |
|---|---|---|
| Build `cargo build -p cmd --release --no-default-features` | exit 0 | exit 0 |
| Unit `llama-engine` | not run | 31 passed, 3 ignored |
| Tool calls, Qwen3-0.6B, auto / required (5 seeds each, `tools.py`) | 5/5, 5/5 | 5/5, 5/5 |
| Tool calls, Qwen3.5-0.8B, auto / required | 0/5, 0/5 | 5/5, 5/5 |
| Tool calls, Qwen3.5-2B-MTP, auto / required | 0/5, 0/5 | 5/5, 5/5 |
| 14 golden cases, temperature 0, seed 42 (`compare_a_b.out`) | | 13 same, 1 different (below) |

The one difference: case `mtp` (Qwen3.5-2B, thinking off). Same text, same tokens and the same MTP
counts (159 drafted, 107 accepted). A's message has `reasoning_content: ""` and B's has none. In A the
parser failed, so the empty `<think></think>` from the generation prompt reached the API, which turned it
into an empty reasoning field. In B the parser reads the generation prompt as part of the template.

Speed: the first pass showed B 4 to 19% slower in every case (`compare_a_b.out`). A second pass ran B
first, then A (`scripts/rerun109.sh`): B was equal or faster in 9 of 14 cases (`compare_a2_b2.out`). Each
build against its own first pass gave the same text with a similar spread (`compare_a_a2.out`,
`compare_b_b2.out`). The gap came from run order on the VM, not from the fix.

## Lessons for later runs

- tar keeps the old file times. cargo then skips the build script, and the C++ bridge is not compiled
  again. The first B builds of this run measured a stale bridge. `run109_vm.sh` now touches the files
  it extracts.
- A binary copied out of `target/release` cannot find its libraries (rpath `$ORIGIN`). A sits beside them
  as `cluaiz-a` while it runs and is deleted afterwards.

## Rerun

On a VM with the repo at `~/cluaiz`, models in `~/homes/g6`, and `fix.tgz` / `cfg.tgz` (the changed
files) in `~`: `bash scripts/run109_vm.sh`, then `bash scripts/rerun109.sh` for the order check.
