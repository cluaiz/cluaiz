<!-- name: test/engine_regression
description: Runs every installed GGUF chat model in every placement mode against a running Engine. -->

# Chat model regression (`test/engine_regression/`)

![Two kinds of tests: cargo test (unit and contract tests, no server) and the test/ folder (journeys against a started server, model regressions, Mac, CPU and cloud scripts), recorded in test/benchmarks with raw logs in test/cloud/runs](../../docs/assets/contributing/test-kinds.png)

## What it does

`run.py` takes every installed GGUF chat model from a running Engine (`/v1/models`, category `chat`),
runs each placement mode (`auto`, `gpu`, `split`, `cpu`) through the real chat API and checks that the
request succeeds, the answer is not empty, and no chat-template control token (`<|...|>`) leaks into
the answer or the reasoning. It records llama.cpp's own timings from the response (`engine.timings`).
With `--llama-bench` it runs official llama.cpp's `llama-bench` with the same placement and settings
and flags a model whose generation speed is below `--min-ratio` (0.85) of llama-bench.

```mermaid
graph LR
    S["running Engine<br/>/v1/models"] --> R["run.py: model x mode"]
    R --> C["/v1/chat/completions<br/>answer, no control tokens, engine.timings"]
    R --> B["llama-bench, same placement<br/>(--llama-bench)"]
    C --> Rep["RESULTS.md (--report)"]
    B --> Rep
```

Modes that cannot fit are skipped by measured sizes: any mode when the file is bigger than free RAM +
free VRAM (unless `--allow-big`), `cpu` when it is bigger than free RAM.

## Run

Defaults (since 2026-11-21): `--api http://127.0.0.1:8011`, and the token and models from
`$CLUAIZ_HOME`; without `CLUAIZ_HOME` (or `--token-file` and `--models-dir`) the script stops, so it
never tests a developer's own Engine on port 8000 or `~/.cluaiz`.

```bash
CLUAIZ_HOME=<test home> CLUAIZ_PORT=8011 target/release/cluaiz.exe serve
python test/engine_regression/run.py --api http://127.0.0.1:8011 \
    --token-file <test home>/session.token --models-dir <test home>/models \
    --modes auto,gpu,split,cpu --runs 3 \
    --llama-bench target/llama-ref/bin/Release/llama-bench.exe --report test/engine_regression/RESULTS.md
```

Exit code 0 when every check passed, 1 otherwise. Options: `--only`, `--skip`, `--runs` (the first run
is the cold one), `--max-tokens` (64), `--allow-big`, `--min-ratio`.

## Crashes of the model process

`runner_crash.py` (Linux and Windows) crashes the process that runs the chat model in 24 cases (a real `ggml_abort`, a
write to address 0, `kill -9` or `TerminateProcess` while it loads, reads a prompt and answers with 1 and 4 slots, 20
crashes in a row, the server killed, Ctrl+C, the App's way to start the Engine) and checks that every request ends with
one error, the server lives, the next request is answered and the program file can be replaced after the server ended. `--isolate off`
runs the same crashes with the model inside the server. The cases of a client that stops reading (`slow_client`, `unread_answer`, `unread_limit`, `own_timings`, `unload_unread`) need small socket
buffers; the first lines of the script say how to start it so. `runner_gpu.sh` runs all of it on an NVIDIA GPU and
shows who holds GPU memory. `runner_speed.py` measures what the process costs per
token. `runner_system.py` holds what they ask of Linux and Windows. Both start their own server on `--home` (a copy of a home with models) and `--port` (from 8121).

```bash
cargo build -p cmd --no-default-features   # debug: the abort and print cases need it
python3 test/engine_regression/runner_crash.py --exe target/debug/cluaiz --home <test home> --model <chat model id> \
    [--media-model <vision model id>] [--other-model <embedding model id>] [--isolate off]
```

Results: [`engine/runtime/src/runner/README.md`](../../engine/runtime/src/runner/README.md#tests).

## Granite tool history

With the isolated Engine running on port 8011, run `python -I test/engine_regression/granite_tool_history_probe.py`.
Use `--first` to select the seed model. The probe compares the recorded tool turn with
OpenAI client-supplied history and a control that omits the call and result. It records prompt
fingerprints, retained facts and tool results, and answers. Missing tool steps or prompt reports
make the run incomplete. Exit zero means the probe collected evidence. Check
each answer_contains_pune value separately. A missing city is a recall failure even when
the script exits zero. Confirm both model IDs are installed before starting.

## Results

[`RESULTS.md`](../benchmarks/README.md): the dev laptop, 2026-10-12. Cloud regression runs use the same script
through `test/cloud/remote/regression_tests.sh` (runs 5 and 9 in `test/benchmarks/`).

## Pending

| Item | Why it matters | Needs |
|---|---|---|
| `RESULTS.md` is from 2026-10-12 | the laptop numbers predate a month of changes | a rerun with `--report` |
