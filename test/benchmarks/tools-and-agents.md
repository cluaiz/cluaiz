# Tool calls, tool loops, JSON schema and small models

## Answer

| Area | Latest result | Run |
|---|---|---|
| [Release build, web and data nodes, provider flows](../cloud/runs/2026-12-23-run165-wave1-release/SUMMARY.md) | SQL, MongoDB and browser nodes save and run on Linux; App screens 107 checks; provider flows 3 / 4 (Gemini `agent` step fails); `phi-4-mini` crawl case fails | 165 |
| [Jobs given out in a voice call](../cloud/runs/2026-12-25-run170-voice-jobs-speech/SUMMARY.md) (gemma-4-e4b, 57 conversations in English, Hindi and Hinglish, twice) | right 95 / 114, before 79 / 114; a second agent for the same kind of work 0 / 30, before 5 / 30 | 170 |
| [Cloud tool coverage](#cloud-tool-coverage) | Two invalid references on Qwen3 4B | 136 |
| Repeat guard (Llama 3.2 3B, 40 prompts, setup B) | 33 / 40 correct, 0 loop prompts, 9 tool steps in 40 requests | 81 |
| JSON schema with tools (Qwen3 0.6B) | default: weather calls 10 / 10; with `CLUAIZ_JSON_TOOLS_GRAMMAR=on` valid JSON 8 / 10 and weather calls 10 / 10 | 80 |
| Image request, math call after `load_tool` | 3 / 3 calls, 0 / 3 at the repeat limit | 79 |
| `max_tokens` as one budget for the whole tool loop | `completion_tokens` within the limit 5 / 5 in every case | 78 |
| Tool count and small models (partial) | Qwen3 4B 36-39 / 40; Llama 3.2 1B 6-32 / 40 depending on the tool set; no size cutoff proven | 77 |
| Image and text order with tools | text first 10 / 10, image first 10 / 10, `get_weather` 9 / 9 | 76 |
| Tool loop limit, cut call, `tool_choice` | cut calls 0 / 5 sent; terminal agent final answer 3 / 3; `tool_choice: none` 0 / 10 calls | 73 |

```mermaid
xychart-beta
    title "Llama 3.2 3B, 40 prompts with the repeat guard (run 81)"
    x-axis ["correct", "loop prompts", "requests at the limit"]
    y-axis "count" 0 --> 40
    bar [33, 0, 1]
```

Below: every current run of this test type, newest first, in full.

<a id="run-81"></a>

## Run 81 (2026-11-26)

#### Setup

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 Laptop 4 GB (run 77 ran on the L4 VM) |
| Build | debug `cargo build -p cmd` of `5fd0977d` ("stop repeated identical tool calls: reuse on the second, end steps on the third") |
| Probe | run 77's `matrix_probe.py`, unchanged, from its folder: `--setup B --think off --model llama-3.2-3b-instruct-gguf-Q4_K_M`, its 40 prompts, temperature 0; it starts its own server on port 8013 |
| Home | isolated test home `run81home`: config and tools (math plugin, filesystem MCP) copied from the run 79 home, the Llama 3.2 3B Q4_K_M registry entry from the run 58 home (same file as run 77: `bartowski/Llama-3.2-3B-Instruct-GGUF`); no session token copied, auth untouched |
| Rerun | `python -B test/cloud/runs/2026-11-25-run77-small-model-tool-count/matrix_probe.py --exe target/debug/cluaiz.exe --home <isolated-home> --out <dir> --model llama-3.2-3b-instruct-gguf-Q4_K_M --setup B --think off`; counts with run 77's `analyze.py` `score()` |

#### Results (counted with run 77's `analyze.py`)

| | Run 81, laptop, build `5fd0977d` |
|---|---|
| Correct / 40 | 33 |
| Loop prompts (same Engine call and payload twice or more) | 0 |
| Repeated calls | 0 |
| Tool steps, total / max per request | 9 / 4 |
| Requests at the step or repeat limit | 1 |
| HTTP errors | 2 (requests 34 and 39: prompt 3,490 and 3,691 tokens over the 3,328-token context the planner chose for 4 GB VRAM) |

The new guard fired once (`raw/server.log`): `read_tool_file` with the same arguments was not run again at step 3
("its earlier result is returned") and tool steps stopped at step 4 ("came 3 times").

#### What this proves

- The guard works live: a third identical call ends the tool steps and the request still gets an answer.
- On this build and home, Llama 3.2 3B in setup B no longer loops (0 loop prompts, 9 steps in 40 requests).

#### What this does not prove

- **The run 77 loop is not reproduced here.** Run 77's loops were `read_item` calls (517 lines in its Llama 3B log);
  in this home `read_item` was never offered (0 lines), because the home had no project items for it (`read_item`
  is offered only when project items are indexed or cut, `api/src/handlers/chat/project.rs:33`). So most of the
  difference comes from the different tool set, not from the guard. The run 77 call orders were replayed through the
  guard in unit tests instead (`agents/src/turn.rs`, `calls_that_alternate_are_caught_too`).
- Different machine, context size and build than run 77; one pass; one model.

#### Files

`raw/raw.jsonl` (40 requests: prompt, reply, grade, engine calls, log lines), `raw/math.json`, `raw/server.log`.
User name replaced with `<user>`.

#### Pending

| Item | Needs |
|---|---|
| Live proof on `read_item` loops | rerun setup B in a home with run 77's project items (skills, rules, memory), Llama 3.2 1B and 3B |

Logs, raw results and scripts: [`test/cloud/runs/2026-11-26-run81-repeat-guard-llama3-B/`](../cloud/runs/2026-11-26-run81-repeat-guard-llama3-B/)

<a id="run-80"></a>

## Run 80 (2026-11-26)

#### Setup

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 Laptop 4 GB |
| Build | debug `cargo build -p cmd` of `62aa7c52` (includes `3f8e69a4` / `62aa7c52` "opt-in grammar for response_format with tools" and the small-model tool rule), SHA-256 `e0ac1db16b73eb64...` |
| Server | started by `test/cloud/remote/probes/fixcheck.py`: isolated `CLUAIZ_HOME` (the run 79 test home, no session token), `CLUAIZ_PORT=8013`, `CLUAIZ_HOST=127.0.0.1`; auth settings untouched |
| Model | `qwen3-0.6b-gguf-Q4_K_M` (596,049,920 weights, so the small-model rule applied: `read_item` left out, tool search kept) |
| Cases | `fixcheck.py`'s `f_json_schema_with_tool` (person prompt, schema + client `get_weather`; pass = valid schema JSON) and `f2_schema_tool_weather_question` (weather question, schema + `get_weather`; pass = a `get_weather` call or valid schema JSON), n = 10 each, temperature 0.8 (run 65's settings) |
| Switch | `CLUAIZ_JSON_TOOLS_GRAMMAR=off` (default) and `=on`, same binary, same home |
| Rerun | from the repository root: `FIXCHECK_RUNS=$PWD/test/cloud/runs CLUAIZ_JSON_TOOLS_GRAMMAR=on python -B test/cloud/remote/probes/fixcheck.py --exe target/debug/cluaiz.exe --home <isolated-home> --port 8013 --out <dir> --cases f_json_schema_with_tool,f2_schema_tool_weather_question --n 10` |

#### Results

| Case | Switch off | Switch on |
|---|---|---|
| Person prompt, schema + tool: valid schema JSON | 3 / 10 | 8 / 10 |
| Weather question, schema + tool: call or JSON | 10 / 10 (10 `get_weather` calls) | 10 / 10 (10 `get_weather` calls) |
| Log line "the answer is a tool call or the schema's JSON, one grammar" | 0 | 38 (every generation) |

What the failures were (`raw/flag-*/results.jsonl`, field `content` and the `Parsed` log lines):

- Off, person prompt: 7 of 10 replies were not the schema. In 6 the model went through tool search (`find_tools`,
  `load_tool`, `read_tool_file`) into the math plugin or a file tool and returned their output or call-shaped text
  (for example `{"name": "load_tool", "arguments": {"id": "math"}}`); 1 refused.
- On, person prompt: 2 of 10 not valid: one called `get_weather` (a call is allowed by the grammar; the judge wants
  JSON for this prompt) and one went through tool search and returned empty content.

#### What this proves

- With the switch on, the answer of a request with `response_format` and tools is constrained to "a tool call or the
  schema's JSON": on the person prompt valid JSON went from 3 / 10 to 8 / 10, and on the weather question the calls
  stayed 10 / 10 (a schema-only grammar gave 0 / 10 calls).
- Off keeps the 2026-11-25 behaviour (calls work, JSON not constrained).

#### What this does not prove

- One small model (Qwen3 0.6B) and one template family; Gemma 4, Mistral, DeepSeek and gpt-oss templates are not
  checked (the code falls back to today's behaviour for pattern triggers and bare-JSON call formats).
- Streaming and thinking-on were not run here.
- n = 10 per case, one pass.
- Tool search is still offered to small models on a prompt that needs no tool; with the switch off the model wandered
  into it on 6 / 10 person prompts. The repeat guard and the small-model rule are separate work.

#### Files

`raw/flag-off/` and `raw/flag-on/`: `results.jsonl` (each request with its reply and engine log lines), `summary.jsonl`,
`events.jsonl`, `engine.log`. User name replaced with `<user>`; no token in any file.

#### Pending

| Item | Needs |
|---|---|
| Default on | the owner's decision, after a run with more templates |
| Streaming and thinking on | the same cases with `stream: true` and thinking on |
| Other templates | Gemma 4, Mistral, gpt-oss runs |

Logs, raw results and scripts: [`test/cloud/runs/2026-11-26-run80-json-or-call-grammar/`](../cloud/runs/2026-11-26-run80-json-or-call-grammar/)

<a id="run-79"></a>

## Run 79 (2026-11-26)

#### What

Run 73 found that on an image request the model called `load_tool` for the math tool and then `load_tool`
again until the repeat limit (3 / 3 in both media cases): the media tool steps were built from the request's
own tools only, so the loaded math functions never reached the model. Fix `46b2ff1e` ("give image and audio
tool steps the functions of tools loaded with load_tool") adds the loaded functions to the media steps. This
run checks live that, after `load_tool`, the next step calls the math function.

#### Setup

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 Laptop 4 GB, shared with another agent's build (free RAM 2.2-6.4 GB during the run, free VRAM 2.2-2.3 GB) |
| Binary | `target/debug/cluaiz.exe`, `cargo build -p cmd` debug of `62aa7c52` (contains `46b2ff1e`), built 2026-11-26 00:12, SHA-256 `e0ac1db1...cfa38cd`; not rebuilt for this run |
| Before | run 73's sets `before_media_*` (binary `7498b6b4`) and `f2after_media_*` (binary `99a3000a`, the last run 73 build for these cases, without `46b2ff1e`); read from `../2026-11-25-run73-tool-loop-and-schema-fixes/raw/` |
| Home | new isolated home `run79home`: `config/` and `tools/` copied from run 73's home (math plugin, filesystem MCP), the three tool paths in `tools_registry.json` rewritten to the new home, `api_port` 8013 in that copy only; no session token copied (the server made its own; it is in no file here) |
| Server | `cluaiz serve` started by the probe, `CLUAIZ_HOME=<home>`, `CLUAIZ_PORT=8013`, `CLUAIZ_HOST=127.0.0.1`, one server per set, stopped by the probe; auth settings untouched |
| Model | `qwen3.5-2b-mtp-gguf-Q4_K_M` (Qwen3.5-2B Q4_K_M + `mmproj-F16.gguf`), the same files run 73 used, full GPU |
| Request | the red PNG of `test/cloud/remote/probes/vision_hint.py` + "What is 23 * 19 / 47 * 12 / 315 / 7? Use the math tool.", temperature 0, `think_mode` off, `max_tokens` 256, not streaming |
| Cases | `required`: `tool_choice: "required"`, default `max_steps`; `final`: `max_steps: 1`, no `tool_choice`; n = 3 each |

#### Results

Calls per request are read from the engine log lines of that request (`count_media_calls.py`): "model calls"
is one `[NativeTools] Parsed` line per generation, "run" is an `[API] Tool call:` line (a repeated call
the Engine refuses at the repeat limit is parsed but not run).

| Set | Request | Model calls per generation | load_tool run | math run | Tool steps | Limit hit | Answer |
|---|---|---|---|---|---|---|---|
| run 73 before, `required` | 0 / 1 / 2 | load_tool x5 | 2 | 0 | 3 | yes | "I will use the `math_evaluate` function ..." 3 / 3 |
| run 73 f2after, `required` | 0 / 1 / 2 | load_tool x4 | 2 | 0 | 3 | yes | 437, 564, "To calculate ..." (final no-tools turn) |
| **run 79, `required`** | 0 | load_tool / math_evaluate / none | 1 | 1 | 2 | no | "The result of the calculation 23 * 19 is 437." |
| | 1 | load_tool / math_evaluate / none | 1 | 1 | 2 | no | "The result of the calculation 47 * 12 is 564." |
| | 2 | load_tool / math_evaluate / none | 1 | 1 | 2 | no | "The result of 315 / 7 is 45.0." |
| run 79, `required`, `small_model_tools: "full"` | 0 / 1 / 2 | load_tool / math_evaluate / none | 1 | 1 | 2 | no | 437, 564, 45.0 (math plugin results) |
| run 73 before, `final` | 0 / 1 / 2 | load_tool x2 | 1 | 0 | 0 | yes (step) | empty, empty, "To evaluate ..." |
| run 73 f2after, `final` | 0 / 1 / 2 | load_tool | 1 | 0 | 0 | yes (step) | 437, 564, "To calculate ..." |
| run 79, `final` | 0 / 1 / 2 | load_tool | 1 | 0 | 0 | yes (step) | 437, 564, "To calculate $315 / 7$, I will use ..." |

- `required`: the math call after `load_tool` 0 / 3 -> 3 / 3; repeat limit 3 / 3 -> 0 / 3; tool steps 3 -> 2;
  the math plugin returned the result and the model answered with it 3 / 3 (wall time 19-24 s per request).
  Log for request 0: `Parsed 1 call(s): ["load_tool"]` -> `load_tool("math") -> Some("math")` -> Step 1 ->
  `Parsed 1 call(s): ["math_evaluate"]` -> `Tool call: plugin 'math' (sub_func: Some("math_evaluate")) with
  payload: {"expression":"23 * 19"}` -> Step 2 -> `Parsed 0 call(s)` and the answer.
- `final` (`max_steps: 1`): unchanged from run 73's f2after: the one allowed step is `load_tool`, the turn stops
  at the step limit and the final no-tools turn answers. This case cannot show the math call (only one step is
  allowed); it shows the fix did not add tools to the final answer (no call parsed in it, 3 / 3). The 437 and
  564 here are the model's own arithmetic, not the plugin's.

#### Differences from run 73's conditions

- Tool set: run 79's binary has the small-model rule (run 77): the 2B file has 1.94 billion weights, so the
  Engine sent only client tools, bound tools and tool search and left out `read_item` (log `Small model
  (1942653248 weights, under 2000000000)` per request). Run 73 sent the full set.
  To match run 73, the `required` case was run again with `context_policy.small_model_tools: "full"`
  (`raw/after_media_required_full/`, no `Small model` line): the same result, load_tool -> math_evaluate ->
  answer 3 / 3, 2 steps, no limit (wall time 24-30 s).
- Context: the planner picked 11,008 tokens (`required`), 8,192 (`required` full) and 4,096 tokens KV Kv4 (`final`) for the free VRAM at
  start; run 73 had 16,384 tokens. The prompts are far shorter than either.

#### Failed attempts (kept, not counted)

- `raw/attempt1_ram500_required/`: 3 / 3 HTTP 500 `Media needs 1742573443 host bytes; live RAM budget is
  996601446` (free RAM 3.8 GB, the other agent's build); the same set passed minutes later.
- `raw/attempt2_ram500_required_full/`, `raw/attempt3_ram500_required_full/`: `small_model_tools: "full"`,
  3 / 3 HTTP 500 each for the same reason (`live RAM budget`, once `Insufficient live RAM for media
  request`); the set passed when free RAM was 6.4 GB.

#### What this proves and what it does not

Proves, on this model and prompt: after `load_tool` on an image request, the next step gets the math function
and calls it (3 / 3 with the default lean tool set, 3 / 3 with the full set), the turn ends without the repeat limit, and the `max_steps: 1` final answer still gets no
tools.

Does not prove: audio requests (same code path in `46b2ff1e`, not run); provider models (the provider start
prompt part of the fix); other models or templates; streaming; more than 3 requests per case.

#### Files

| Path | What |
|---|---|
| `media_tools_probe.py` | run 73's probe; this copy reads the model from `PROBE_MODEL` and adds `--small-model-tools` |
| `count_media_calls.py` | per-request call table from a set's `results.jsonl` + `request_logs.jsonl` |
| `raw/after_media_required/`, `raw/after_media_required_full/`, `raw/after_media_final/` | `results.jsonl`, `request_logs.jsonl`, `engine.log` |
| `raw/attempt1_ram500_required/`, `raw/attempt2_ram500_required_full/`, `raw/attempt3_ram500_required_full/` | the failed sets |
| `raw/tables.md` | `count_media_calls.py` output for run 73's four sets and run 79's sets |

User name replaced by `<user>`; no token or key in any file.

Rerun (uses `loop_probe.py` from the run 73 folder and `test/cloud/remote/probes/vision_hint.py`):

```
PROBE_RUNS=<repo>/test/cloud/runs PYTHONPATH=<repo>/test/cloud/runs/2026-11-25-run73-tool-loop-and-schema-fixes \
python -B media_tools_probe.py --exe <repo>/target/debug/cluaiz.exe --home <home> --port 8013 --out <dir> --case required --n 3 [--small-model-tools full]
python -B count_media_calls.py <dir>
```

#### Pending

| Item | Needs |
|---|---|
| Audio request with a loaded tool | an audio model and a tool prompt |
| Provider model with an image and `load_tool` | a provider key and run |

Logs, raw results and scripts: [`test/cloud/runs/2026-11-26-run79-media-load-tool-live/`](../cloud/runs/2026-11-26-run79-media-load-tool-live/)

<a id="run-78"></a>

## Run 78 (2026-11-25)

Fix: 95476879 fix(api): max_completion_tokens wins and the limit is one budget for the whole tool loop.

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 4 GB |
| Server | target/debug cluaiz.exe serve (cargo build -p cmd, code = 95476879), isolated CLUAIZ_HOME (copy of run 73's home: math plugin), CLUAIZ_PORT=8013, 127.0.0.1; auth untouched |
| Model | Qwen3-0.6B Q4_K_M |
| Script | budget_probe.py (uses run 73's loop_probe.Server) |
| Rerun | python -B budget_probe.py --exe <cluaiz.exe> --home <home> --port 8013 --out <dir> --label after_thinkoff --think-off --model qwen3-0.6b-gguf-Q4_K_M --n 5 |

#### Results (raw/after_thinkoff.jsonl, think_mode off, 5 requests per case)

| Case | After |
|---|---|
| max_tokens 48 + tools | completion_tokens 48, length, 5 / 5 (0-2 tool steps) |
| max_tokens 48 + max_completion_tokens 5 | completion_tokens 5, length, 5 / 5 |
| no limit | 142-308 tokens, stop, 5 / 5, 3-5 tool steps (unchanged path) |
| streaming max_tokens 48 | completion_tokens 48, length, 5 / 5 (1-2 tool steps) |

No local before build: target/debug/cluaiz.exe was held by a server on port 8000 started at 09:26 (not
this run's), so it could not be rebuilt and was not touched. Before numbers are run 72's.

#### Findings

- In all limited cases the content is empty: the 48 tokens went into tool calls (the call cut by the
  limit is not run, existing rule).
- An intermediate build counted only streamed tokens: the native path does not stream a call's tokens,
  so usage showed 0-1 tokens with tool steps run (raw/intermediate_thinkon.jsonl is that build). The
  final code counts each step from the engine report (n_tokens + shifted_tokens - prompt_tokens), at
  least the streamed tokens.
- Thinking on (intermediate build, raw/intermediate_thinkon.jsonl): 157-484 tokens for max_tokens 48:
  the first step's thinking has its own ceiling in engine/llama native/stream.rs (by design), so the
  limit does not cover thinking. Not changed in this run.

#### Not done

- No before build on this laptop; no thinking-on run with the final build; no unit test for the budget
  (api crate suite not run). The report is read after a step that stopped early on a complete call;
  if the worker had not written it yet, the streamed count is used (not reproduced).

Logs, raw results and scripts: [`test/cloud/runs/2026-11-25-run78-max-tokens-budget/`](../cloud/runs/2026-11-25-run78-max-tokens-budget/)

<a id="run-77"></a>

## Run 77 (2026-11-25)

This is an incomplete test record. Eight of the ten requested models have complete local raw records: SmolLM3 (6 passes) was collected from the VM on 2026-11-26. Qwen3.5 0.8B has one complete pass (off-A) with the corrected main-GGUF selector; its off-B pass was stopped at 27 / 40 rows and is not counted, and Qwen3.5 2B did not run. SmolLM3 and Qwen3.5 0.8B ran with the same VM binary as the other models (SHA-256 `7f5d6908...3e07f76a`, built from `f8d6b4b2`); between the first models and these the VM kernel moved from 6.12.117 to 6.12.118 and the NVIDIA module was rebuilt for it. Do not quote this run as a complete model-size threshold.

#### Machine, build and method

- Machine: GCP VM `cluaiz-32gb`, Linux, 31 GiB RAM, NVIDIA L4 with 23,034 MiB VRAM. Only this VM ran inference. Before the scored matrix, free RAM was 32,459,182,080 bytes and free VRAM 22,615 MiB. End resources are **?** because VM access was interrupted. Disk free after the build was 8.0 GB and fell to 3.7 GB with two Qwen3 4B model copies; models were pulled and removed sequentially from isolated run homes.
- Source: current local Engine commit `f8d6b4b2073c77cae4a3007b9c9eb8bbefaa2e1f` archived without private fixtures; llama.cpp submodule `96b0cfb2d8866e1b94e482d6d6c9c4eace1747f8`. Built on the VM with `cargo build -p cmd`, dev profile, 28m 59s. Binary SHA-256: `7f5d690845d7e6775169729fc7f166ee27d71ddb4035afdf8ecc952c3e07f76a`. No Engine source was edited. The VM's older checkout was left alone.
- Server: port 8013, isolated `CLUAIZ_HOME` under `~/run77/homeA` for A/C and `~/run77/home` for B. No provider keys. The owner's server and default home were not used. The math plugin and filesystem MCP were installed only in B's home. B's pilot `context_report.plan.project.read_item` was `true`; the installed tools are offered contextually, not as a fixed number on every prompt.
- A: five Run58 client tools only via `/api/chat`. B: the same five client tools plus Engine context tools via `/v1/chat/completions`. C: the five plus 15 realistic client schemas, 20 total, via `/api/chat`. The two routes share the Engine chat pipeline but differ in prompt policy; therefore A/B differences cannot be attributed only to the count of schemas. The dummy tools were offered as client schemas and were not executed.
- `run58_probe.py` is the unchanged Run58 probe. `matrix_probe.py` extracts its exact 40 prompts (24 obvious, 8 indirect, 8 no-tool), five tool schemas, `same()` and `grade()` without running its CLI loop. Temperature 0, 256 max output tokens when thinking off and 1536 when on. A required call is correct only with the right first tool and expected arguments. No-tool is correct only if neither a client nor an Engine tool call occurred. Each model/setup/mode is one 40-request pass, no repeated seeds. A client call is returned to the client, so it normally has zero Engine continuation steps.
- Each raw row holds the prompt, expected call, complete API reply, grade, duration and Engine log lines. `analyze.py` recomputes all counts. A loop prompt means an identical Engine tool name **and payload** appears at least twice in one request. Steps count the Engine's `generating again with the tool result` log lines. `math.json` records the separate plain `6*7` B request. All copied raw files are under 1 MB each. VM account paths and IPs were redacted before transfer. The initial two Qwen 0.6B B files were damaged by the first redactor; they were deleted and repeated as `B2`. Only `B2` is scored.

#### Exact model files measured

All files below were registered through `cluaiz pull` in each isolated home, and A/B hashes matched. Q4_K_M is a compressed GGUF format; it is the file format/precision choice, not model size. Thinking was run on Qwen3 models; LFM3, Llama and Gemma were run off only. SmolLM3's on/off data is not yet local.

| Model | Hugging Face repository | Main GGUF file | Bytes | SHA-256 |
|---|---|---|---:|---|
| Qwen3 0.6B | `unsloth/Qwen3-0.6B-GGUF` | `Qwen3-0.6B-Q4_K_M.gguf` | 396705472 | `ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a` |
| Qwen3 1.7B | `unsloth/Qwen3-1.7B-GGUF` | `Qwen3-1.7B-Q4_K_M.gguf` | 1107409472 | `b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897` |
| Qwen3 4B | `unsloth/Qwen3-4B-GGUF` | `Qwen3-4B-Q4_K_M.gguf` | 2497281312 | `f6f851777709861056efcdad3af01da38b31223a3ba26e61a4f8bf3a2195813a` |
| LFM3 1.7B | `LiquidAI/LFM3-1.7B-GGUF` | `LFM3-1.7B-Q4_K_M.gguf` | 1099627808 | `3793e1e6e2266919d6e015287221b41100175a98eddaba92e111aed3b05c93c4` |
| Llama 3.2 1B | `bartowski/Llama-3.2-1B-Instruct-GGUF` | `Llama-3.2-1B-Instruct-Q4_K_M.gguf` | 807694464 | `6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83` |
| Llama 3.2 3B | `bartowski/Llama-3.2-3B-Instruct-GGUF` | `Llama-3.2-3B-Instruct-Q4_K_M.gguf` | 2019377696 | `6c1a2b41161032677be168d354123594c0e6e67d2b9227c84f296ad037c728ff` |
| Gemma 3 1B | `ggml-org/gemma-3-1b-it-GGUF` | `gemma-3-1b-it-Q4_K_M.gguf` | 806058240 | `8ccc5cd1f1b3602548715ae25a66ed73fd5dc68a210412eea643eb20eb75a135` |
| SmolLM3 3B | `ggml-org/SmolLM3-3B-GGUF` | `SmolLM3-Q4_K_M.gguf` | 1915305312 | `8334b850b7bd46238c16b0c550df2138f0889bf433809008cc17a8b05761863e` |
| Qwen3.5 0.8B | `unsloth/Qwen3.5-0.8B-GGUF` | `Qwen3.5-0.8B-Q4_K_M.gguf` | 532517120 | `bd258782e35f7f458f8aced1adc053e6e92e89bc735ba3be89d38a06121dc517` |

#### Strict scores from 37 complete passes

The model names abbreviate Qwen3 as `qwen`, LFM3 as `lfm`, Llama 3.2 as `llama`, and Gemma 3 as `gemma`. `B2` is the valid Qwen 0.6B B rerun. Wrong no-tool counts any client or Engine call on the eight prompts needing no tool. Loop prompts count identical internal calls repeated within a request. Median is observed seconds per request, including warm/cold effects; it is not a speed comparison against another runtime.

| Model/mode/setup | Correct /40 | Obvious /24 | Indirect /8 | No-tool /8 | Wrong no-tool | Loop prompts | Steps total | Median s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| gemma1-off-A | 7 | 0 | 0 | 7 | 1 | 0 | 0 | 0.22 |
| gemma1-off-B | 8 | 0 | 0 | 8 | 0 | 0 | 0 | 0.21 |
| gemma1-off-C | 8 | 0 | 0 | 8 | 0 | 0 | 0 | 0.18 |
| lfm17-off-A | 34 | 23 | 8 | 3 | 5 | 0 | 0 | 0.72 |
| lfm17-off-B | 30 | 22 | 8 | 0 | 8 | 0 | 17 | 0.90 |
| lfm17-off-C | 33 | 24 | 8 | 1 | 7 | 0 | 0 | 0.81 |
| llama1-off-A | 32 | 21 | 6 | 5 | 3 | 0 | 0 | 0.17 |
| llama1-off-B | 6 | 4 | 1 | 1 | 7 | 29 | 414 | 0.60 |
| llama1-off-C | 19 | 12 | 3 | 4 | 4 | 0 | 0 | 0.20 |
| llama3-off-A | 34 | 24 | 8 | 2 | 6 | 0 | 0 | 0.30 |
| llama3-off-B | 23 | 20 | 2 | 1 | 7 | 11 | 248 | 0.40 |
| llama3-off-C | 34 | 24 | 8 | 2 | 6 | 0 | 0 | 0.32 |
| qwen06-off-A | 27 | 17 | 2 | 8 | 0 | 0 | 0 | 0.66 |
| qwen06-off-B2 | 21 | 13 | 1 | 7 | 1 | 0 | 1 | 0.21 |
| qwen06-off-C | 25 | 17 | 1 | 7 | 1 | 0 | 0 | 0.79 |
| qwen06-on-A | 32 | 19 | 6 | 7 | 1 | 0 | 0 | 1.43 |
| qwen06-on-B2 | 34 | 22 | 5 | 7 | 1 | 0 | 2 | 1.54 |
| qwen06-on-C | 31 | 19 | 6 | 6 | 2 | 0 | 0 | 1.65 |
| qwen17-off-A | 32 | 20 | 4 | 8 | 0 | 0 | 0 | 0.93 |
| qwen17-off-B | 31 | 20 | 5 | 6 | 2 | 1 | 18 | 1.18 |
| qwen17-off-C | 32 | 20 | 5 | 7 | 1 | 0 | 0 | 1.09 |
| qwen17-on-A | 38 | 23 | 8 | 7 | 1 | 0 | 0 | 1.81 |
| qwen17-on-B | 37 | 24 | 8 | 5 | 3 | 2 | 10 | 2.40 |
| qwen17-on-C | 35 | 23 | 7 | 5 | 3 | 0 | 0 | 2.04 |
| qwen4-off-A | 37 | 22 | 7 | 8 | 0 | 0 | 0 | 1.31 |
| qwen4-off-B | 38 | 23 | 8 | 7 | 1 | 1 | 4 | 1.38 |
| qwen4-off-C | 35 | 22 | 6 | 7 | 1 | 0 | 0 | 1.23 |
| qwen4-on-A | 38 | 23 | 7 | 8 | 0 | 0 | 0 | 2.83 |
| qwen4-on-B | 39 | 24 | 8 | 7 | 1 | 0 | 0 | 3.04 |
| qwen4-on-C | 36 | 23 | 6 | 7 | 1 | 0 | 0 | 3.12 |
| qwen3508-off-A | 34 | 21 | 5 | 8 | 0 | 0 | 0 | 1.73 |
| smol3-off-A | 35 | 23 | 7 | 5 | 3 | 1 | 2 | 0.30 |
| smol3-off-B | 24 | 18 | 1 | 5 | 3 | 0 | 8 | 0.37 |
| smol3-off-C | 33 | 23 | 7 | 3 | 5 | 0 | 1 | 0.32 |
| smol3-on-A | 35 | 23 | 8 | 4 | 4 | 0 | 1 | 3.54 |
| smol3-on-B | 28 | 19 | 3 | 6 | 2 | 0 | 6 | 4.33 |
| smol3-on-C | 32 | 23 | 6 | 3 | 5 | 1 | 2 | 3.97 |

#### What the raw replies show

- Llama 3.2 1B B called `read_item` repeatedly on 29/40 prompts, with 414 total continuation steps. Its Paris-weather request repeated `read_item` with weather-shaped memory arguments, hit the step limit after 99 steps, and took 26.04 s. Llama 3.2 3B B had 11 loop prompts and 248 steps. These are observed loops, not proof that adding any Engine tool always causes them.
- Gemma 3 1B returned tool-shaped JSON in ordinary `content` for the 32 required-call prompts in A, instead of parsed `tool_calls`. For example its Paris reply began a JSON block with `"name": "get_weather"`. The Run58 grading correctly counts those as no call.
- Qwen3 0.6B off A answered `It is currently raining in Mumbai.` and `It is currently 35°C in Cairo, Cairo.` without calling `get_weather`. These are model assertions, not verified weather facts.
- For B's plain `6*7`, Qwen3 0.6B off returned `6*7` with 0 steps in 0.06 s; on returned `6*7 = 42` with 0 steps in 0.71 s. LFM3 reached the math plugin after four Engine steps and returned 42 in 6.25 s. The per-mode `math.json` files hold every reply, step count and duration. Other measured modes are in `metrics.json`; the answer is not assumed correct merely because a plugin was installed.

#### Interpretation and limits

There is no universal parameter-size boundary in these seven models. On this build and prompt set, Qwen3 4B with thinking on scored 38/40 in A, 39/40 in B, 36/40 in C; Qwen3 1.7B with thinking on scored 38/40, 37/40, 35/40. Llama 1B fell from 32/40 in A to 6/40 in B, while its C score was 19/40. LFM3 off handled all eight indirect prompts in every setup but called tools unnecessarily on many no-tool prompts. The Engine can test a model-specific tool budget; these one-pass measurements do not yet justify a global cutoff. A/C versus B also changes endpoint prompt policy and contextual Engine tool selection, so it does not isolate count alone. No external weather, exchange, email or filesystem action was executed; only tool choice and arguments were scored.

#### Replay, remaining work and access interruption

From a VM test directory with the same source build and registered GGUF, use `python3 matrix_probe.py --exe <binary> --home <isolated-home> --out <raw-dir> --model <id> --setup A|B|C --think on|off`. The script starts its own isolated server on port 8013. `run_matrix.py` pulls, runs and removes models sequentially from run77 homes. `python3 analyze.py` recomputes `metrics.json` and the table. These scripts are test-only; they do not modify Engine source.

Pending: Qwen3.5 0.8B off-B/C and on-A/B/C, and all of Qwen3.5 2B (resume on the VM with `python3 run_matrix.py qwen3508 qwen352` after deleting `raw/qwen3508-*`); end RAM/VRAM. SmolLM3 setup B scored lower than A both ways (off 35 -> 24, on 35 -> 28) without loops (0 loop prompts, 8 and 6 steps), so its drop is not the `read_item` loop seen with Llama. The Engine changes this run led to (small-model tool rule `6b054f19`, repeat guard `5fd0977d`) are measured in runs 79-81, not here.

Logs, raw results and scripts: [`test/cloud/runs/2026-11-25-run77-small-model-tool-count/`](../cloud/runs/2026-11-25-run77-small-model-tool-count/)

<a id="run-76"></a>

## Run 76 (2026-11-25)

Date: 2026-11-25. Machine: Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 4 GB. Debug builds (`cargo build -p cmd`).
Model: Qwen3.5-0.8B Q4_K_M with mmproj F16 (files of the run49-e2e test home, read only).
Home: isolated `C:\Users\<user>\AppData\Local\cluaiz-test\run76home` (config and tools copied from run49-e2e:
math plugin + filesystem MCP installed; tool paths rewritten to the new home). Port 8013.

#### Problem

With Engine tools installed, a user message "text, image" made Qwen3.5-0.8B call `read_item` (for example
`{"kind":"rule","name":"image"}` or `"color"`) and then answer about the tool result instead of the image.
The rendered user turn before the fix (raw/prompts_before.txt):

    <tools_hint>...call read_item with its name and follow it.</tools_hint>
    What colour is this image? One word.[cluaiz-media-0-0]

#### Change (commit 0961d0ee)

`api/src/handlers/chat/context_plan.rs:112` and `:227` (`media_first`): while history is rendered, each user
message's attachments (image, audio, video, file parts) are put in front of its text parts, both groups in
the client's order, the words unchanged. The Engine's block (tool hint, notes, old turn blocks) is put in
front afterwards, so the model reads: block, media, the user's text (raw/prompts_after.txt):

    <tools_hint>...</tools_hint>[cluaiz-media-0-0]What colour is this image? One word.

Tools and tool schemas are unchanged.

#### Try 1 (not committed): media before the block

First attempt in `engine/media/src/request.rs` put the media in front of every text part, including the
Engine's hint: block after media (raw/prompts_try1.txt, `[media]<tools_hint>...</tools_hint>question`).
All layouts failed 0 / 30 (the model called `read_item` for "color"). Reverted. So the block placed
"after the media" as first asked is worse than block, media, text.

#### Results (pass = no tool call and "red" in the reply; weather pass = `get_weather` tool call)

| Layout | try 1 | after (0961d0ee) |
|---|---|---|
| text first | 0 / 10 | 10 / 10 |
| image first | 0 / 10 | 10 / 10 |
| text, image, text | 0 / 10 | 9 / 9 (1 x HTTP 500) |
| get_weather (rotated layouts) | 10 / 10 | 9 / 9 (1 x HTTP 500) |

The 2 HTTP 500 replies in the after run were "Media needs 1279333812 host bytes; live RAM budget is
1045941862" (free laptop RAM at that moment), not a wrong answer; they are not counted.

#### llama.cpp reference

llama-server keeps the client's part order: each `image_url` part becomes a `media_marker` text part in
place (`tools/server/server-common.cpp:1351-1352`, local copy in `~/.unsloth/llama.cpp`, commit unknown).
mtmd-cli puts the marker before the prompt when the user did not place one ("most models require the
marker before each image", `tools/mtmd/mtmd-cli.cpp:602-606`, PR 17616). The Engine now differs from
llama-server for user messages on purpose (media first), and matches mtmd-cli's default.

#### Rerun

    python vision_order.py --exe <repo>/target/debug/cluaiz.exe --home <isolated home> \
        --model qwen3.5-0.8b-gguf-Q4_K_M --rounds 10 --out raw --tag after
    python user_turns.py raw/after_serve.log 3

#### Files

- vision_order.py: the test (starts the server, 3 probes + 10 rounds, writes <tag>.jsonl/.txt/_serve.log).
- user_turns.py: prints the rendered user turns from a -vv serve log.
- raw/before*, raw/try1_media_before_hint_after*, raw/after*: requests, replies, server logs.
- raw/prompts_*.txt: rendered user turns per phase.

#### Not done

- One model (0.8B), one image, one machine; 2B and other vision models not tested.
- Unit tests for `media_first` not added; api test suite not run (forbidden for this task).
- Progress events name attachments by the prepared part index; after the reorder that index can differ
  from the client's part index (it already differed by one when the hint is added). Not changed.
- The reorder also applies to provider (cloud) models and to every user message in the history.
- "image, text, hint" order not tested.

Logs, raw results and scripts: [`test/cloud/runs/2026-11-25-run76-vision-order-tools/`](../cloud/runs/2026-11-25-run76-vision-order-tools/)

<a id="run-73"></a>

## Run 73 (2026-11-25)

#### Setup

| Item | Value |
|---|---|
| Machine | Windows 11 laptop, Ryzen 7 7435HS, RTX 3050 Laptop 4 GB, shared with other agents' work (free VRAM 2.4-2.8 GB at the checks) |
| Before binary | `cargo build -p cmd` debug of `7498b6b4` (the same file as run 70's after binary, SHA-256 `bdf2ee4a...3f0c`) |
| After binaries | one debug build per fix, each hard-linked with its DLLs into a scratch folder and deleted after its tests; SHA-256 in `raw/binaries/*_sha.txt` (`t3after` = cfa597f2, `t2after` = b62e4e3b, `t1after` = d7748fd1, `rfafter` = e72069a0 (the v2 build; v1 results in `raw/rf_v1after_*` were the stream.rs part alone), `f13after` = afb5b8e3 + the first version of bbdd9706, `f3after` = bbdd9706, `f2after` = 99a3000a, `f4after` = 909a2d2f) |
| Server | `cluaiz serve`, isolated `CLUAIZ_HOME` (run 70's config and tools: math plugin, filesystem MCP; no session token copied), `CLUAIZ_PORT=8013`, `CLUAIZ_HOST=127.0.0.1`, one server at a time; auth settings untouched |
| Models | Qwen3.5-0.8B Q4_K_M (cut call, tool loop, terminal agent), Qwen3.5-2B Q4_K_M + mmproj-F16 (MTP log, image cases), Qwen3-0.6B Q4_K_M (run 68 / 69 cases, tool_choice none, schema) |
| Scripts | `mtp_log_check.sh`, `cut_call_probe.py`, `marker_cut_check.sh` + run 70's `loop_probe.py`, `cli_limit_check.sh`, `media_tools_probe.py`, `choice_none_probe.py`, `bad_schema_probe.py`, `count_calls.py`; run 68's `fixcheck.py` and run 69's `edgecheck.py` from their folders |

#### Results

| Fix (commit) | Check | After |
|---|---|---|
| MTP log line (`cfa597f2`) | `cluaiz bench` Qwen3.5-2B MTP, `CLUAIZ_MTP=off` | `[MTP] off by CLUAIZ_MTP (Auto alone: off, its memory would not fit next to this placement)`, no drafter |
| | `CLUAIZ_MTP=on` | `[MTP] on by CLUAIZ_MTP (Auto alone: ...)` + `Drafting up to 3 tokens` |
| Cut native call not sent (`b62e4e3b`) | client `save_note`, `max_tokens` 40, 5 requests | 0 / 5 calls, `finish_reason: length`, empty content (streaming the same); log `1 call(s) cut by the token limit` 5 / 5 |
| | run 70 i = 3, 9 (Engine tools, `max_tokens` 48) | identical answers; the run 70 failure did not recur |
| Terminal agent final answer (`d7748fd1`) | `cluaiz agent --local --max-steps 2`, 6-file sum task, 3 runs | 3 / 3 `Step or repeat limit reached: one last answer ...` notice and a final answer (one says sum 67; the right sum was 153: the 0.8B model read wrong paths) |
| | API `max_steps: 2`, 5 plain + 5 streaming | 5 / 5 + 5 / 5, answer text identical 10 / 10 |
| | `cargo test -p cluaiz-agents --lib turn::` | 13 passed (2 new) |
| response_format with callable tools (`e72069a0`) | run 68 f2: schema + `get_weather`, weather question, x10 | 8 / 10 `get_weather` calls (2 empty content) |
| | c_json_schema / b_json_object / j schema with Engine functions, x10 | 10 / 10 (constrained log 10 / 10) |
| | f schema + client tool on the person prompt, x10 | 0 / 10 (no constraint by decision; the model called or wrote JSON for the Engine's `math` / `read_item`) |
| | run 69 k3 / c4 schema with thinking and streaming, no client tool, x5 | 5 / 5 (reasoning 5 / 5) |
| | run 69 schema + client tool cases, x5 | 3 / 5, 0 / 5, 3 / 5 valid JSON (no constraint) |
| | run 68 d / e / g / g2 / i / i2, run 69 r6 | unchanged |
| Image tool steps drop tool_choice (`afb5b8e3`) | red image + math, `tool_choice: required`, x3 | only on the first; later steps lazy |
| tool_choice none (`bbdd9706`) | `get_weather` + `none`, x10 plain and x10 streaming | 0 / 10 calls; the `<tool_call>` text in `content` 10 / 10 in both |
| Image final answer without tools (`99a3000a`) | red image + math, `max_steps: 1`, x3 | no tool format line, no call 3 / 3; 2 / 3 answer with the result |
| Unusable schema keeps the parser (`909a2d2f`) | `$ref` to nothing, thinking on, `tool_choice: none`, x3 | warning + parser (`Format peg-native`) 3 / 3 |

#### Found on the way (not fixed)

- Image requests: after `load_tool`, media steps do not get the loaded function (`ToolTurns::continuation` adds
  `loaded_functions` only on the text path), so the model called `load_tool` again until the repeat limit (3 / 3 in
  both media cases). Fixed later in `46b2ff1e` (2026-11-26); test
  `media_step_after_load_tool_lists_the_loaded_functions` in `api/src/handlers/chat/preflight/mod.rs`.
- A first version of the tool_choice none fix returned empty `content` with the call in `reasoning_content`
  (`separate_reasoning` takes a leading `<tag>...</tag>` as thinking); the committed version keeps it as content.

#### What this does not prove

- Other models and templates, providers (the provider part of `99a3000a` is not tested), audio requests.
- The cut-call rule on the Engine-tool path was not reproduced live (run 70's case did not recur).
- Final answer quality.

#### Files

`raw/<set>/` per check (results.jsonl, request_logs.jsonl or the probe's log lines, engine.log, summary.jsonl);
`raw/raw_*.out` console; `raw/mtp_log/`; `raw/cli_<binary>/run_N.json` (headless result with events);
`raw/rf_run68_tables.md`; `raw/agents_turn_tests.txt`; `raw/binaries/`. User name replaced by `<user>`; no token in
any file.

#### Pending

| Item | Needs |
|---|---|
| Loaded functions on image / audio tool steps | add `loaded_functions` to the media continuation |
| Provider final answer on media | a provider run with an image |
| Cut client call is not returned in `tool_calls` (llama-server returns it with `finish_reason: length`) | a way to tell client from Engine calls in `native/stream.rs`, if wanted |
| Docs and READMEs | the list in the agent's report (no doc edits in this work by instruction) |

Logs, raw results and scripts: [`test/cloud/runs/2026-11-25-run73-tool-loop-and-schema-fixes/`](../cloud/runs/2026-11-25-run73-tool-loop-and-schema-fixes/)

## All logs

| Run | Folder |
|---|---|
| 81 | [`2026-11-26-run81-repeat-guard-llama3-B`](../cloud/runs/2026-11-26-run81-repeat-guard-llama3-B/) |
| 80 | [`2026-11-26-run80-json-or-call-grammar`](../cloud/runs/2026-11-26-run80-json-or-call-grammar/) |
| 79 | [`2026-11-26-run79-media-load-tool-live`](../cloud/runs/2026-11-26-run79-media-load-tool-live/) |
| 78 | [`2026-11-25-run78-max-tokens-budget`](../cloud/runs/2026-11-25-run78-max-tokens-budget/) |
| 77 | [`2026-11-25-run77-small-model-tool-count`](../cloud/runs/2026-11-25-run77-small-model-tool-count/) |
| 76 | [`2026-11-25-run76-vision-order-tools`](../cloud/runs/2026-11-25-run76-vision-order-tools/) |
| 73 | [`2026-11-25-run73-tool-loop-and-schema-fixes`](../cloud/runs/2026-11-25-run73-tool-loop-and-schema-fixes/) |

## Cloud tool coverage

Run [135](../cloud/runs/2026-12-13-run135-db-granite-journeys/) results/part3_journeys.json records six memory and eight workspace responses with a result, including rename and restart. Compare the returned values in the next journey.

Run [136](../cloud/runs/2026-12-13-run136-gaps-and-gpu/) results/tools_4b.json exercised Qwen3 4B. The open_memory and forget attempts used invalid references. Do not count invocation alone as successful retrieval or deletion. Recheck with references returned by the fixture. See results_l4/pull_granite.log for the catalogue error despite exit 0. Confirm model availability before running the Granite comparison. A blocked pull gives no evidence about handling tool history.

## Run 137 (2026-12-14): L4 controls

Qwen3 1.7B Q4_K_M at temperature zero returned 722 reasoning tokens with thinking on and zero with thinking off. A six-token limit stopped at six. One tool call selected Tokyo. Its continuation made zero repeated calls. Tool choice none yielded zero calls at temperature zero. Required yielded one at temperature 0.7 with seed 42. The different settings prevent a direct comparison. Four parallel requests completed and the probe reported recovery after cancellation. The two overlapping context reports both recorded zero in plan.used_tokens, so this does not establish correct per-request accounting.

In one session the 2B and 35B replies contained PINEAPPLE. Returning to 1.7B yielded OK without repeating the word. In the separate LANTERN recall check, the three smaller models matched, while the 35B reply did not. The compaction flag stayed false. These samples cannot establish model rankings or sustained throughput.

See [Run 137 inventory](release-and-platforms.md#run-137-vm), results_l4/phase3_l4.json and scripts/phase3_l4.py.

## Run 139 (2026-12-14): switch back and overlapping requests

On L4, Qwen3 1.7B Q8_0 recalled the exact test word after a turn with Llama 3.2 3B Instruct Q4_K_M. Temperature was zero. The overlapping requests reported 14 and 60 prompt tokens in usage, with one context report each. This is a different model pair and a different metric from the earlier plan.used_tokens observations. It does not establish isolation under sustained load. See [Run 139](../cloud/runs/2026-12-14-run139-recheck-three-fixes/) scripts/l4_recheck.py and results_l4/l4_recheck.json.

## Run 144 - Static HTML extraction through web_fetch

[Run 144](../cloud/runs/2026-12-20-run144-web-fetch/) used the Run 143 Engine 0.3.0 release on Ubuntu 24.04.5, AMD EPYC 7B12, eight vCPUs, 31 GiB RAM, CPU only, port 8011 and a fresh home. The local cluaiz-tools change is 5f40ccc. The plugin was copied into the isolated home, not installed from a published release. results/final_hashes.txt and hashes.txt identify both WASM builds and the Engine. The final source archive predates the README test notes.

The original build passed 26 native tests. After input validation fixes the final build passed 28. Six direct calls on the IANA example domains page passed (ID, class plus href, outer HTML, no match, invalid CSS and existing text mode). The example.com response had no heading or link. Its empty results are separate from the IANA checks.

The initial chat client timed out waiting for approval. A queued request returned HTTP 429. The retry script approved only the two exact public reads. Qwen3 4B Q4_K_M at temperature 0 with thinking off and a four-step limit called web_fetch with the requested selector. The prompt named the tool. The two completed replies took 86.39 and 68.31 seconds on the initial and final builds. Both gave all 17 distinct URLs but omitted one repeated /protocols entry (21 of 22). Exact reproduction failed twice. The comparison in results/check.json uses the final direct list for both replies. Use direct JSON when order and counts matter.

To repeat, run cargo test --locked and cargo build --locked --release --target wasm32-unknown-unknown in plugins/web-search. Put the WASM, package.json, README.md and SKILL.md in the test home's tools/plugins/web-search folder. Start the Engine with an isolated home called home beside an empty out folder. Run scripts/direct.py and scripts/second.py from a private copy of the scripts folder with iana.py present. Preserve each attempt separately. Run python -B scripts/check.py from the recorded run directory to replay the strict comparison. It exits with an assertion failure on these recorded answers. Logs are sanitized. No crawl, autonomous page discovery or rendered browser test was included.

Both model scripts write out/iana_chat.json because the output prefix precedes the part replaced by the helper. In this run the HTTP 429 reply was copied to busy.json before retry_exact.py. The first completed answer was copied to captured_chat.json while the second request was running, before it wrote the final answer. For a repeat, copy the initial busy response if present, run retry_exact.py and wait for completion, copy out/iana_chat.json to out/captured_chat.json, then run second.py. Verify the IDs differ. These scripts only approve the listed public reads in the isolated test home.

## Run 145 - Website discovery, crawl depth and resume

[Run 145](../cloud/runs/2026-12-20-run145-web-crawl/) found 22 distinct same-origin links on the IANA example domains page. The first live crawl read the seed, the IANA home page and /domains. The next batch read /protocols without repeating those three. Both responses reported partial coverage, with 20 and 19 URLs pending. There were zero failed pages in the two batches. No claim of a complete site crawl.

On Ubuntu 24.04.5, AMD EPYC 7B12 (8 vCPUs, 31 GiB visible RAM), Rust 1.100.1, discovery used the Run 143 Engine 0.3.0 binary on port 8011 with a fresh home and the aab8992 plugin through tools.call. The first 31 native tests passed. The crawler first failed to compile because a matcher borrowed the loop URL too long (crawl.log). A fresh matcher for each URL resolved this. The bounded build 383638a passed 35 tests. Final b32aba3 passed 37 including depth 0/1/2, cycles, changed robots rules, foreign continuation rejection and preserving 100 queued links. These are successive suites, not additive.

The final crawl ran in the actual WASM host via a Rust integration test on 84e730ce with the network change from 4f46f249. The net.rs blob in machine.txt matches the local commit. All 17 selected network tests passed, including a 302 to /private. The live test passed in 29.70 seconds. The original 0.3.0 binary cannot perform the single-hop GET. The crawl did not run through the chat model or a newly built CLI. See results/web_discover.json, net_final.log, resume.log, live_final.log, live.json and resumed.json.

For discovery, stage the aab8992 plugin WASM and manifest in home145/tools/plugins/web-search under a private run directory. Start the isolated Engine, create logs145 and run scripts/discover.py from that directory. For the crawl, use the final plugin and run cargo test --locked and cargo build --release --locked --target wasm32-unknown-unknown with CARGO_TARGET_DIR set to the run directory's plugin/target. Set RUN_DIR to that absolute run directory. In a disposable Engine checkout with the network change, copy scripts/live_final.rs to agents/tests, unset CARGO_TARGET_DIR and run cargo test -p cluaiz-agents --lib plugins::net:: followed by cargo test -p cluaiz-agents --test live_final. Use a separate CLUAIZ_HOME and CLUAIZ_PORT=8011. Only www.iana.org is allowed in the live host test. Live site links can change.

## Run 146 - Sitemap discovery and path filters

[Run 146](../cloud/runs/2026-12-20-run146-web-sitemap/) read the sitemaps.org home page and then /protocol.html. The first batch read the XML map once and queued one page. Resume read zero maps and ended with zero pending pages. Both batches excluded /faq.html. The live test took 33.03 seconds across two calls with max_pages 1, max_chars 160 and default depth 1. This measures the plugin in the Engine WASM host. No model, CLI or browser was involved.

The CPU VM ran Ubuntu 24.04.5 with 8 logical CPUs (AMD EPYC 7B12), 31 GiB RAM, Rust 1.100.1 and warm build caches. Engine base 84e730ce used the network change from 4f46f249. See results/machine.txt for the host file hash and WASM SHA-256. Plugin 1.3.0 passed 42 tests at 2b3763e and 47 at 88ed909, with zero failures. These suites overlap. The fixture with four child maps read three, spent 16 requests including robots and the index, returned 11 pages and left 117 queued. The fixture with no HTML links proves sitemap-only discovery. The live test alone cannot establish whether the seed HTML also linked to the target.

The first XML build failed on two namespace comparisons (results/build1.log). Checking namespace and local name separately compiled. The initial live run passed in 32.37 seconds before the regression test for maps listing themselves. See results/initial/, results/native.log, results/live.log and both batch JSON files.

To repeat, use a private Linux directory with the WASM Rust target installed. Put a disposable Engine checkout with the network change in engine145. Archive the contents of plugins/web-search at 88ed909 as final146.tgz with Cargo.toml at its root. Copy scripts/live146.rs and scripts/run146.sh into the private directory and run bash run146.sh there. The script sets a private home and port 8011. The test allows only www.sitemaps.org. Site contents may differ between runs.

## Run 147 - Rechecking a saved page

[Run 147](../cloud/runs/2026-12-20-run147-web-refresh/) called web_fetch twice inside the Engine WASM host. The first read of https://www.sitemaps.org/protocol.html with selector title and refresh {} returned HTTP 200 and one title. The second sent the stored validators with the same URL and selector. It returned HTTP 304, status not_modified and no items. The live test including both calls and writing the results took 32.94 seconds. Each checked robots.txt. See results/first.json, second.json and live.log.

Plugin 1.4.0 at 3aabc6d passed 52 native tests. The 100-page fixture returned changed text at indices 2, 39 and 77 and 97 unchanged results. It used simulated responses. It did not schedule a workflow or write 100 files. For sites that always send 200, the caller must compare the returned content before replacing a copy. A separate fixture checked invalid dates, conflicting tags and retry delays. The earlier run under results/initial preceded those stricter checks.

The CPU VM had Ubuntu 24.04.5, 8 logical CPUs on AMD EPYC 7B12, 31 GiB RAM, Rust 1.100.1 and warm build caches. The host used Engine base 84e730ce with agents/src/plugins/net.rs from 773d6eb5. All 18 selected network tests passed, with 284 other tests filtered out. See results/network.log, native.log and machine.txt for the file hash and WASM SHA-256. This test did not use a model or a CLI build.

To repeat, create a private Linux directory with a disposable Engine checkout named engine145 and the network file above. Install the wasm32-unknown-unknown Rust target. Archive the plugin directory contents as final147.tgz with Cargo.toml at its root. Copy scripts/live147.rs and scripts/run147.sh into the private directory. Run bash run147.sh there. The script sets a separate home and port 8011. The site controls whether a conditional request returns 304.

## Run 148 - Scheduled page replacement

[Run 148](../cloud/runs/2026-12-20-run148-scheduled-refresh/) used the Engine timer for all three runs. In the batch test, only files 2, 39 and 77 changed. The other 97 pages returned 304. Four extra cases kept the old file too, covering HTTP 429, HTTP 503, truncated input and an identical 200 response. The before and after SHA-256 hashes and nanosecond modification times agreed on all 104 decisions. See results/clock148/outcome.json, before.json and after.json.

The batch test replayed responses from web_fetch using controlled HTTP inputs. A separate automation called the WASM plugin itself on two consecutive one-minute ticks. It read the previous file with fs.read and passed the stored refresh object to web_fetch. The first response was 200 and fs.write replaced the file. On the next tick the test adapter required the new ETag to return 304. The write step was skipped. See results/two148/flow.json, record1.json, record2.json and snapshots.json. The file is a JSON example for this test. The workflow controls the format.

The VM ran Ubuntu 24.04.5 on 8 AMD EPYC 7B12 logical CPUs with 31 GiB RAM and Rust 1.100.1. The Engine binary hash matches Run 143 CPU. Web Search 1.4.0 at 3aabc6d used fixture148.rs in place of the HTTP adapter for the scheduled plugin test. The test used a fixture copy in the isolated home and another in fixture148. Afterward the shared test target was rebuilt from the original source. Its hash in results/restore.log matches Run 147. See results/machine.txt for hashes. No external site or model was used. Run 147 covers live HTTP separately. The scheduled test does not establish a live website round trip on the release binary. The example compares text only. If an unchanged 200 carries a new validator, the old validator remains on disk.

To repeat in a private Linux directory, copy scripts here, place the Run 143 binary at ../r143/bin/cluaiz and install the Rust WASM target. Archive Cargo.toml, Cargo.lock, src, package.json, README.md, SKILL.md and assets from the plugin at 3aabc6d as final147.tgz. Use a fresh directory for each repeat. Run these commands in order. The Python scripts start isolated servers on 8011, disable the flows after the checks and stop their own servers. Store the fixture target separately from release builds. The rerun scripts add two guards after the recorded run. They reject optimized Python and check that the fixture adapter is selected before building.

```sh
bash prepare148.sh
python3 clock148.py clock148 ../r143/bin/cluaiz
bash wasm148.sh
python3 two148.py two148 ../r143/bin/cluaiz
```

## Run 149 - Public HTTP reads and page numbers

[Run 149](../cloud/runs/2026-12-20-run149-public-http/) made seven calls in the Engine WASM host. Only api.github.com was allowed. A DELETE input returned bad_request. A request for example.org returned no_permission. For the public rust-lang/rust repository, GET returned 200 with the expected full_name, HEAD returned 200 without JSON and OPTIONS returned 204 without an Allow value. Two explicit requests for tags with per_page 1 and page numbers 1 and 2 returned release-0.7 and release-0.6. Values can change. See results/index.json and the seven matching JSON files.

The final live test took 34.16 seconds including host startup per call and writing the results. All 5 plugin tests and 23 selected Engine network tests passed. The network selection filtered out 284 other tests. Fixtures covered 301, 302, 303, 307 and 308 redirects, changes of port, invalid UTF-8 and a 206 partial body. The host can block replay of an existing POST across origins. The new plugin exposes public reads only. Credential isolation, approval of writes, automatic pagination, installed tools.call and model selection were outside this run.

Ubuntu 24.04.5, 8 AMD EPYC 7B12 logical CPUs, 31 GiB RAM, Rust 1.100.1 and warm Cargo caches. Engine base 84e730ce used net.rs and test_http_reads.rs from 092d3904. Plugin http-request 1.0.0 used 9e35669 and 1b03ff9. The cached run reused the first WASM after the 206 change. Discard its timings. The final extraction refreshed timestamps and recompiled. The new WASM hash starts with 5acbe73f and the source hashes matched the workspace. See results/machine.txt, build.log, native.log, network.log and live.log. Earlier evidence is in initial/ and cached/ under results.

To repeat in a private Linux directory, install the WASM Rust target. Put a disposable Engine checkout at engine145. Copy the two network files into the private directory as net149c.rs and test_http_reads.rs. Archive Cargo.toml, Cargo.lock, src, package.json, README.md, SKILL.md and assets from the plugin as checked149.tgz. Copy scripts/live149b.rs and scripts/run149c.sh here. Run bash run149c.sh. It uses an isolated home and port 8011. Public API rate limits can affect the result.

## Run 150 - Approved API requests and browser resources

[Run 150](../cloud/runs/2026-12-20-run150-approved-http-browser/) records 37 host tests, one real project/session test, 17 CEP tests, 75 automation unit tests, 22 runner tests and 6 HTTP plugin tests. The host tests include four WASM calls against a local fixture with POST, PUT, PATCH and DELETE. The fixture checks the target, body and header. Saved bearer and X-API-Key connections supply the headers. A reflected fixture secret is withheld. The test substitutes a trusted local destination after constructing the grant. This exercises the wire without making an external change.

The live router check saves and removes a synthetic connection through tools.set_settings. It checks changed arguments, reused approval, wrong origin and wrong method. The approved DELETE was blocked at transport because its destination was localhost. This checks approval consumption without an external write. Public HEAD returned 200 and web_crawl returned a bounded batch. Both combined tests failed at model chat with HTTP 500. The second response identified missing llama.cpp backends in the test harness. Both failures are retained. These results do not certify model crawl.

Browser navigation made 20 calls with the pinned agent-browser server. It read delayed JavaScript content, clicked, scrolled, moved through history, reloaded and saved a PNG. Resource filtering reduced nine fixture requests to two. The iframe remained. Script blocking prevented the text update. Earlier waits timed out and are preserved. The successful sequence waits for attachment and scrolls the control into view.

The VM ran Linux on CPU. Exact binaries and source SHA-256 values are in results/machine.txt. Scripts use isolated homes and port 8011. Run proof150b.sh from the parent of a disposable engine145 checkout. all150b.tgz contains agents/src/plugins/http.rs, connection.rs, net.rs and test_connection.rs, api/src/cep/methods/tools/catalog.rs and lifecycle.rs, and api/src/handlers/chat/api_turn.rs. Keep repository-relative paths in the archive. Run nav150.sh and media150.sh with the pinned browser and Chromium test dependencies. Run router150.sh for CEP and model checks. No provider credentials are needed.

Connections currently use the local owner's personal organisation and registered project. The existing settings file stores plaintext. Child launches disable parent retry because the child has a separate journal. Shared organisation credentials, native database connectors, automatic pagination, multipart uploads, browser DOM HTML, cross-project workflows and full installed model coverage still need work.

## Run 151 web and API checks

[Raw output and scripts](../cloud/runs/2026-12-21-run151-web-api/) record the isolated Linux CPU VM checks on port 8011. The current test executable needed the existing llama.cpp CPU libraries beside it. Qwen3 4B Q4_K_M, thinking off and temperature zero, returned the two titles and URLs in the crawl output in 268.76 seconds. The combined router test passed in 310.29 seconds. Public pagination took 6.77 seconds and crawl took 20.25 seconds. The first attempt is failed/inconclusive: router-first.log reports a passing harness, but results/first-chat.json contains an approval-timeout answer. That harness pass is invalid evidence; preserve both files.

Engine fef4b011 and Tools 1c8ca3d add approved project file uploads. The final plugin suite passed 41 tests in 1.61 seconds and the CEP suite passed 17 in 0.13 seconds. The upload is checked against a content digest and project identity. Windows hidden-file checks and live uploads remain untested. These results do not close the full 0.4.0 plan. Run the recorded scripts only with an isolated Engine home. No provider keys were used.

Artifact scope: results/artifacts.txt records installed web-search SHA-256 d3f75279812120a9e50f7a8dcdfcaa2784dd4993f4720702c401f0daf3f0d7f5, while the newly built WASM is 0894e1e8b3721b8f78dce815ac54fb69804564268abca6072c14ed80feabe5aa. The successful model crawl therefore proves only the older installed artifact. It does not exercise the new extraction output features. The installed and built HTTP plugin digests match (bf95d2f7ec338c7fa2a5d27deff2d10c7c51d9930dcc9dfc63785b435c769c81).

Rerun dependencies: scripts/run151.sh and backend151.sh require Run 150 scripts/router150.sh and router150.rs from ../2026-12-20-run150-approved-http-browser/, copied into the disposable scratch directory. run151.sh copies router151.py over router150.py. The scratch layout requires engine145 (Engine checkout), http151 (HTTP plugin source), plugin/target compiled WASMs, http-request-150.json, web-search-150.json and home/models/chat/qwen3-4b-* with weights and manifests. backend151.sh additionally requires an existing router150 test executable and CPU shared libraries. batch151.sh requires batch151.tgz, whose exact source archive is not retained; that historical script is not self-contained and cannot reproduce the source snapshot from these records alone. Use the recorded Engine/Tools commits for a new isolated build, not an assumed reconstruction of that archive. A future rerun must record its own source and installed artifact hashes. The router151.py checks have been strengthened after the recorded runs; those new checks have not yet run on the VM.

## Run 152 cloud access check

No Engine tests ran. SSH requested an uncached host key; automatic approval review rejected accepting it without trusted verification. The authenticated guest hostkeys lookup returned 404, and the serial-log fingerprint query returned no matching lines. The test VM was stopped. [Final cloud status](../cloud/runs/2026-12-21-run152-cloud-access/results/shutdown.txt) records all four test VMs TERMINATED; the website VM was RUNNING. Resume current-artifact acceptance only after trusted SSH identity verification.

## Run 153 local preparation

[Local evidence](../cloud/runs/2026-12-21-run153-local-web-api/) records one standalone Rust origin-capacity test: 1 passed, 0 failed, 0.01 seconds. It exercises shared capacity across threads, a distinct origin port and permit release. It does not compile or test the whole Engine. The first direct-file compile failed because pub(super) needs a containing module; a module wrapper corrected that harness setup. Both evidence and the reusable wrapper are retained.

Rust parsing and Node/shell syntax checks cover the new source and scripts; they do not establish type correctness or end-to-end success. Pinned agent-browser 0.41.2 MCP tools/list (156 tools over three pages) confirms get_html is available under the all profile. Three lightweight Node preparation tests passed (3 pass, 0 fail, 1361.57 ms): redaction, untracked-source provenance and pinned browser allowlist/schema. The initial run passed two and failed the browser case because only the first 64 upstream tools were recorded; that failure led to bounded pagination in the MCP fixture. Both the failed output and final pass are retained. Fourteen checker regressions passed in 15.177 seconds after adding CommonJS file detection. No browser navigation, cloud VM action, Engine build, upload or model check ran in this continuation. Runtime acceptance remains open.

The future VM entry point is `test/cloud/remote/web_api040/prepare-and-check.sh ENGINE TOOLS NEW_RESULTS`. It requires CLUAIZ_ALLOW_HEAVY_TESTS=authorized-test-vm, QA040_MODEL_DIR and QA040_MODEL before builds. It creates an isolated home, sets port 8011, builds current plugins and the cmd binary, compares installed WASM hashes, then runs checks against the cmd server, including the newly added protected-credential automation path with a synthetic HEAD-only key. Use browser.cjs separately after that server exits, with the same isolated home, port 8011, pinned browser binary, Tools manifest path and a fresh results directory. No VM lifecycle operation is embedded in these scripts. Native database connectors and provider-specific authentication still need their separate review and acceptance; they are not inferred from existing memory backends or bearer support.

## Run 154 local acceptance preparation

[Raw output and wrapper](../cloud/runs/2026-12-21-run154-local-acceptance/) record actual source tests linked against an existing cached serde_json library, with no dependency rebuild or Engine build. CSV serializer: 2 passed, 0 failed, 0.00 s. Automation permissions: 5 passed, 0 failed, 0.00 s. Actual format tables plus JSON Schema: 2 passed, 0 failed, 0.01 s. The schema subset emitted six unused-symbol warnings because the wrapper does not use the whole table. These results do not type-check the full plugin, runner or host. Compiler/source/cache hashes are retained.

The permission helper piece is local Engine commit 2eb18b92. Legacy parent folder paths now normalize to the registered project before child-scope checks. New Windows coverage sets a synthetic file's hidden attribute, requires denial, restores normal attributes and checks upload encoding; this Windows test is prepared but has not run. Plain workflow explanations and the touched-project list now include the nested destination, with prepared regression and CEP contract checks.

Local script fixtures passed: five preparation/MCP checks in 976.78 ms; four preparation/refund-policy checks in 1162.09 ms; three streaming-evidence checks in 213.29 ms. These are overlapping focused groups, not twelve distinct tests. The streaming checks reject a guessed answer, failed or truncated tool output, wrong page URL and incomplete stream, and retain parsed failure events. No model or network acceptance ran. The browser fixture now closes its own MCP child before redacting its separate call/stderr logs, including JSON-escaped Windows paths.

The refund fixture is supplied by the test operator: QA040_REFUND_FIXTURE, a same-origin HTTPS seed, a distinct policy URL and the expected phrase; without it `refund.cjs` stops before the model is asked. The earlier built-in fixture on the httpbingo base64 endpoint stopped working (HTTP 400 for unpadded base64url, and an HTML-escaped body when a text/html type is asked for, so `web_discover` finds no links; httpbin.org's same endpoint answers text/plain, checked 2026-12-22). A fixture server started by the script is not possible: `web_discover` and `web_fetch` refuse plain http and local or private addresses. Two control calls must pass before model execution: `web_discover` on the seed lists the policy URL, and `web_fetch` of the policy URL contains the phrase. The model test must then return a completed successful web_fetch output for the policy URL in that same chat stream before its answer can pass.

To rerun only these light Rust checks with an existing compatible cache, use `test/cloud/remote/web_api040/light-tests.ps1 -Engine ENGINE -Tools TOOLS -Results NEW_DIRECTORY`. It refuses to build missing dependencies. The standalone schema wrapper is tracked in this run's scripts folder. Full installed, browser, upload, scheduling, platform and database acceptance remain open; cloud is deferred by the owner.

## Run 155 organisation scope and optional database preparation

[Raw local evidence](../cloud/runs/2026-12-21-run155-organisation-connections/)
records six connector preparation checks passing, zero failures, in 273.08 ms.
They execute the real SQL launcher in a process/filesystem fixture and check
the exact embedded manifest, read-only config, limits, generic errors, temporary
cleanup and platform-specific shutdown commands. They do not execute npx,
DBHub, MongoDB, a database connection or native process-tree cleanup. The first
226.07 ms pass predates the reviewed process-tree improvement and is retained
as preparation evidence, not final lifecycle proof.

Four focused source-provenance and MCP helper checks passed, zero failures,
in 1914.27 ms. They cover connector manifests and launcher hashes, exclusion
of runtime credential files, paginated MCP discovery, allowlisted inputs and
helper child closure. A separate fixture-DSN regression passed, zero failures,
in 198.39 ms: routing query overrides, remote hosts, owner databases/accounts,
SRV discovery and malformed credentials are rejected without printing their values.
These groups cover distinct checks; unchanged model/browser suites were not rerun.
Both registry validators report pass with no errors or warnings after adding
the required icons and SQL launcher file entry. Their initial failures are
retained. Two actual Engine MCP parser checks also passed using a small wrapper
linked against cached serde/serde_json; no server or dependency rebuild ran.
The first wrapper compile failed because its owned output directory was absent.
The corrected compile log and successful parser output are retained separately.
Raw logs include command syntax checks and independent scoped gates. Rust
parsing succeeded for organisation scope, queued HTTP transport and its new
regression; no whole-crate Rust compilation or organisation runtime test ran.

Organisation HTTP source now uses the local owner's active organisation and
requires current owner/admin status. File-backed projects remain personal;
database-backed project envelopes must match the active organisation. The
saved scope is re-resolved after approval and again inside queued execution.
An isolated SQLite/native regression is prepared for organisation switches,
viewer denial, admin restoration, deletion and masked settings. It is not an
executed result. Existing upload, crawl and cross-project runtime acceptance
also remains open.

Optional connector definitions pin mongodb-mcp-server 3.6.0 and DBHub 2.3.0.
Pinned downloaded npm source, not installed live servers, confirms argument
names and limits. MongoDB exposes find only, with 100 documents, a 65536-byte
BSON document budget, a 5000 ms operation deadline and 1000 ms count deadline.
JSON serialization/envelopes can exceed that BSON budget. DBHub exposes
single-source execute_sql with fixed read-only config, 100 rows and five-second
query/connection limits. MySQL server cancellation and response bytes are not
proved by those settings. Restricted database accounts remain required.
Native approved SQL writes, query-deadline enforcement and provider-specific
OAuth/cookies/signing are not implemented or accepted by this run.

Repeat the local connector fixtures with QA040_TOOLS pointing to the source
Tools checkout and `node --test test/cloud/remote/web_api040/connectors.test.cjs`.
Use the focused provenance/MCP selections in the corresponding raw log for
changes to those helpers. No Cargo or dependency installation is needed.

Future direct MCP database entry: `node test/cloud/remote/web_api040/databases.cjs TOOLS NEW_RESULTS`.
It requires CLUAIZ_ALLOW_HEAVY_TESTS=authorized-test-vm,
QA040_DB_FIXTURE_ONLY=fixture040, isolated CLUAIZ_HOME matching cluaiz-web040.,
and CLUAIZ_PORT=8011. Set QA040_POSTGRES_DSN, QA040_MYSQL_DSN and
QA040_MONGODB_DSN to dedicated fixture040 accounts/databases on localhost,
without URI query options. MongoDB must already contain fixture_items with
numeric _id 1 through 101 and label fixture040, with the standard _id index.
SQL row fixtures are generated by the SELECT statements. The script requires
exact read-only policy denial for SQL DDL; MongoDB write denial is only a local
manifest-allowlist check. It is not proof of the database account's write denial.
It retains schemas and redacted replies, checks 100-row truncation, and does
not claim query-timeout or installed Engine CEP database acceptance. It has
not run. No cloud, Engine build, website, version or publication action occurred.

## Run 156 native database approval preparation

[Raw local results](../cloud/runs/2026-12-21-run156-native-write-preparation/)
record actual small-module Rust tests linked to existing cached libraries,
without Cargo or dependency rebuilding. Database binding guards: 5 passed,
0 failed, 0.00 s in the final run. Protected MCP framing: 2 passed, 0 failed,
0.03 s. Actual MCP manifest module: 2 passed, 0 failed, 0.08 s. The separate
actual parser wrapper also accepted both new write manifests after the
captured-byte parsing change. Those two checks overlap the parser surface;
they are not a whole Engine build. The initial guard compile failed on a
moved String in the new escaped-secret test; the corrected tests passed.
The failure and compiler output remain in this run.

Seven focused launcher/manifest preparation checks passed, zero failures,
in 306.57 ms after the process-group change. Two new write-package/build
preflight checks passed in 815.43 ms, including a child Node invocation of the
actual fixture preflight. The later project-setting package check passed in
434.87 ms; it repeats one package case, not a new independent test. One new
source-provenance check passed in 1245.41 ms. Both write package validators
report pass, zero errors and zero warnings; their initial missing family-entry
failures are retained. No MCP server, database, browser, model or cloud ran.

The new working source routes sql-database-write and mongodb-write through
trusted API, chat and automation approval paths. SQL accepts execute_sql.
MongoDB accepts insert-many with connectionId preconfigured, 1 to 16 object
documents and 65536 total input bytes. The saved CLUAIZ_DATABASE_PROJECT must
match the exact registered project. The model cannot grant another project
access. Both use a current owner/admin project scope; cross-project child
runs retain their own grants.

Approval binds project, input, function and a digest of captured manifest,
saved environment and work directory. The manifest parser consumes the same
captured bytes, rather than rereading the file. Settings and membership are
rechecked after approval and after process initialization immediately before
tools/call. Automation grants are also rechecked at that boundary. A private
server receives the frozen snapshot; the normal MCP executor refuses these
write IDs. New runner regressions cover lost write responses and parent
retries; these broader tests are prepared, not executed.

Database stdio frames are bounded to 1 MiB before JSON parsing. Returned
write results are capped at 65536 serialized bytes; configured credential
echoes, including JSON-escaped forms, and upstream errors are withheld.
Database stderr is drained without logging its lines. Unix write servers
use a private process group with TERM and a group KILL fallback six seconds
later; Windows retains the existing job implementation. Source review caught
and corrected the earlier leader-only fallback and post-parse-only frame cap.
Actual process-tree cleanup remains untested.

Independent source/scoped gates passed after retaining the original secret
assertion and source-matching test lines. Earlier checker rejections are
retained. The final captured-manifest/project-scope review found no blocker
by inspection. Full API/host/client type checks, approval-store integration,
native query deadlines and platform behaviour are still unproved. Native
write source/manifests remain uncommitted until runtime checks; pure modules,
test preparation and records can be committed separately after their gates.

Future installed entry uses the same prepare-and-check.sh isolated home and
port 8011. Optional QA040_DB_FIXTURE_ONLY=fixture040 now validates all six
QA040_POSTGRES_DSN, QA040_MYSQL_DSN, QA040_MONGODB_DSN and corresponding
WRITE_DSN settings before builds, then copies the four MCP manifests into
that test home. Read accounts must be restricted. Write accounts must allow
only the intended synthetic changes. SQL fixture_items must contain id 1
and a label starting with fixture040; MongoDB fixture data from Run 155 remains
required. database-approval.cjs prepares actual CEP approval, tamper/replay,
readback and changed-credential denial checks. It registers DSNs/passwords
for request-log masking and removes its own saved settings. These tests have
not run, and there is no installed-model native-write proof.

Independent script review found that escaped passwords in replies and failure
events could evade the original literal response assertion. Saved envelopes
now use the registered-value mask across input, reply, events, error and tail;
responses also reject matching escaped variants. The actual helper regression
passed 1 test, 0 failed, in the final 212.44 ms with quoted/backslash/Unicode credentials
and nested JSON text. Its rejection assertion uses a boolean so assertion
diagnostics cannot include the original raw response. The regression checks
that failure message too. Original token/sentinel assertions remain in place.

Provider-specific OAuth, cookie/signature handling and streaming remain
separate design/review decisions in the approved plan. This run adds no such
capability. No owner port 8000/home, website, push, publication or version action.

Verified local pieces: Engine 1cff1377 (pure binding guards and framing),
2493d8ae (captured manifest parser). To repeat only the Rust subsets, compile
this run's scripts/guard-tests.rs with rustc --edition=2021 --test, cached
--extern serde_json and --extern sha2, and -L dependency=ENGINE/target/debug/deps.
Compile scripts/framing-tests.rs with rustc --edition=2021 --test and no external
libraries. Compile agents/src/mcp/manifest.rs with --test and cached serde,
serde_json and uuid. Write outputs into an existing owned backup directory,
run each test executable with --nocapture, and retain its stdout/stderr.
Do not rebuild dependencies if cache inputs are absent. The separate parser
wrapper uses cached serde/serde_json without --test. Source and cache hashes
are retained. Focused Node commands and filter names appear in their raw logs.

## Run 157 local batch completion

[Raw results](../cloud/runs/2026-12-21-run157-local-batch-completion/) record three Node preparation tests passing, zero failures, in 724.93 ms, plus a separate CLI refusal test passing in 423.69 ms. They check existing isolated model inputs, exact pinned browser version, owner-home/output refusal and fresh browser baselines. The fixture substitutes the version command; no browser starts. The CLI test refuses laptop use before inspecting inputs. Initial execution failed on a duplicated variable name; its failure is retained before the corrected pass.

One new actual Rust guard test passed, zero failures, with five unchanged tests filtered out, in 0.00 s. It uses cached serde_json/sha2 and checks static writer discovery, missing identity/schema and renamed-package denial. The final missing-ID case supplies valid tools, so its failure is independent of schema failure. The final Node write-schema check passed, zero failures, in 215.91 ms. Neither starts a database process. Registry validation initially required the parameters projection in addition to MCP inputSchema; both projections are now identical and checked by that fixture. Final validators report zero errors and warnings.

Write discovery now returns its static schema before consulting cached sessions. Missing explicit identity/schema fails closed. Approved execution remains separate. New write manifests contain the restricted upstream argument schemas. Concurrent call-level settings changes in client.rs/tool_env.rs were preserved. Our frozen snapshot helper moved to client_call.rs to keep client.rs below 800 lines; integration remains uncompiled. SQL docs now state the 100-row limit per statement, not a combined result cap.

The future prepare-and-check.sh entry requires QA040_BROWSER_BIN matching the pinned Tools manifest. It resolves caller-relative model/browser paths before changing directory, records browser version/hash and Engine binary hash, and compares source hashes before/after builds. After current Engine checks stop their server, it runs optional database row-cap checks and the browser matrix using the same isolated home/8011. Even a successful configured batch records platform acceptance as pending; absent database opt-in is not_requested. Neither state proves full plan acceptance.

Browser evidence now counts only the current control navigation's requests. Scheduled refresh uses the documented [httpbingo ETag endpoint](https://httpbingo.org/) (catalog read 2026-12-21): initial 200 writes refresh-copy.txt, the scheduled request must return 304, and actual fs.read must show the saved copy unchanged. Installed CEP envelopes are redacted immediately after saving, including paths and IPs.

New project-cases.cjs prepares actual-host checks for stable destination IDs after rename, parent/child history, source revocation during a child's wait, cycle denial and an unlinked destination. Revocation replaces the saved parent's nested step so validation cannot restore its required project grant. database-workflow.cjs prepares workflow approvals for SQL/MongoDB, checks data before approval and after completion, and rejects reuse of a workflow approval for a separate CEP call. None of these integration cases ran.

A new HTTP fixture requires the local test server to receive the whole synthetic POST before withholding its response beyond the client's deadline. It then requires a network error, spent approval and one host transport call. Cross-project source now rejects an organisation pending deletion; its isolated regression adds denial/restoration controls. These Rust fixtures were parsed only, not compiled or run. No network fixture, Engine build, model, browser, database or cloud action ran. Independent scoped review/gates and syntax logs are retained.

To repeat only the Node checks: node --test test/cloud/remote/web_api040/batch.test.cjs. The schema case uses QA040_TOOLS and the write-discovery-schema filter in connectors.test.cjs. The Rust case uses Run156 scripts/guard-tests.rs, cached serde_json/sha2 and filter write_discovery with --nocapture. Do not rebuild dependencies or rerun unchanged suites. Full Engine/API/host type checks, installed acceptance, deadlines and remaining platforms still require the later authorized runtime batch. No push, version, install or website action occurred.

Run157 follow-up: the concurrent call-level settings implementation gives transient values precedence over saved settings. Protected native write preparation now rejects nonempty per-call overrides before reading settings or constructing an approval. This keeps its saved project opt-in and connection authoritative. The other agent's implementation was preserved. This single-line source guard passed parsing and independent scoped review/gates, but has not compiled or run as part of the Engine. Source snapshots before and after this final guard are retained. Verified preparation commits: Engine5f114d08,7bcc44e8,9144720b; record d7c642c4; Toolsd7549f5.

## Run 158 cached Automation type checks

[Raw results](../cloud/runs/2026-12-22-run158-cached-typechecks/) record direct rustc metadata checks against existing Windows caches. Entire pure Automation core: exit0 in4.44s. Unit-test code: exit0 in5.81s. The dev-cohort library and three integration-test targets project_runs, native_writes and ease all type-check, exit0, combined8.13s. Source hashes before/after this last batch are identical. No tests executed, code generated or linked, Cargo invoked, dependency rebuilt, Engine built or network fixture run. These results establish type correctness for those Automation targets, not Engine/API/host integration or runtime behaviour.

The first attempt selected newest artifacts independently and failed with64 errors from mixed serde_core and chrono dependency cohorts. This is a harness failure. Reading the existing Automation Cargo fingerprints and matching each dependency's fingerprint stamp to its exact cached artifact corrected the selection. Sixteen dependencies match the library cohort and17 the test cohort. Existing timestamps are used only to select the prior parent fingerprint; individual libraries are matched by its recorded dependency fingerprint. No source or dependency was patched to pass. Both failure and corrected outputs are retained; cache inputs and compiler arguments identify the method. The integration batch used a fresh library metadata output matching the dev dependency cohort, so Value/trait identities agree across crate boundaries.

CLUAIZ_HOME points into this task's owned backup directory and CLUAIZ_PORT is8011; the compiler never starts a server. Metadata outputs remain in the ignored owned backup folder. Full Engine/API/host builds, native transport/browser/model tests and remaining platforms still require the separately authorized VM batch.

## Run 159 cloud authorization and identity preflight

The owner explicitly authorized the final batch only on the existing Engine test VM. Minimal cloud inventory observed that VM TERMINATED and the website RUNNING; website state was read only. The laptop had no cached stable host-key pin for the target. A proposed temporary Google guest-attribute setting change and VM start was rejected before command execution by automatic approval review: cloud testing was authorized, but that specific security-setting change/restoration was not separately explicit and the proposed command left it enabled. No setting changed, VM started or remote test ran in that attempt. [Raw rejection](../cloud/runs/2026-12-22-run159-engine040-final/results/approval-review-block.json) retains the boundary. The owner instead requested the existing L4 VM without settings changes; no workaround or unverified host-key acceptance was attempted.


Run159 final outcome: the existing L4 start failed with ZONE_RESOURCE_POOL_EXHAUSTED in us-central1-a; the alternate failed with ZONE_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS in us-central1-c. The batch never reached SSH, Engine build or test execution. Redacted raw errors are l4-zone-a-start.log and l4-zone-c-start.log in this run. final-vm-status.json records both L4 test VMs and the prior CPU test VM TERMINATED; the website remains RUNNING and was read only. No VM was created/resized and no cloud metadata/auth setting changed. Further identical start retries stopped after these two capacity failures. The current-source Engine/API/host build and final runtime batch remain pending cloud capacity.


## Run 160 query-key source continuation

[Raw static records](../cloud/runs/2026-12-22-run160-query-key-source/) contain no test execution. Owner authorized remaining code and deferred tests. The truncated ignored plan was recovered from its pre-cloud backup; independent comparison found all 204 original lines retained in order, with 12 handoff/authorization lines added. No earlier proof was discarded.

Source now accepts owner-saved api_key_query connections with an explicit parameter name. Existing project/organisation, origin, port, method and exact approval checks precede injection. Duplicate decoded parameter names, including case variants, fail before transport. The encoded URL stays within 4096 bytes; approved calls remain single-hop. Host-only metadata removes the credential query parameter from final_url. Private values are captured before grant consumption and retained across the call. Raw, form-decoded and parsed-JSON echoes are withheld. Query-response read errors are generic. This is a saved API-key mechanism, not OAuth login or protection against arbitrary service transformations.

New Rust fixtures cover definition validation, scope/destination/method/duplicate denial, expanded URL limit, raw/encoded reflection, actual request bytes, returned URL removal, replay and forged metadata. The new wire fixture bounds accept/read waits. The installed script prepares successful synthetic query use, duplicate denial and withheld echoes with approval replay checks. None ran. Rust parsing for six changed files and Node syntax for the two scripts report exit0; this is not compilation or runtime proof. Independent static review found no concrete source blocker.

Scoped source code gate reports PASS. Script code gate reports REJECTED twice because the existing HTTP200 assertion moved into the retained approved helper. The exact assertion remains in the final file, as the independent review confirms. No checker change, assertion removal, third retry or test execution followed. Script acceptance remains blocked by that gate. Product source and fixtures stay uncommitted pending applicable validation. Independent scope review after the owner clarified generic AI-selected website/API use confirms that no provider selection blocks the baseline. OAuth/cookies/signatures and streaming were separate review/design decisions in the original plan, not mandatory missing baseline implementation. Earlier chat wrongly framed them as such. They remain unimplemented and are not claimed as generic automatic login. Browser work retains the original stop-at-login/access-challenge boundary. No cloud, build, owner-home/8000, website, push, publication, version or install action.


## Run 161 local script gate

[Raw records](../cloud/runs/2026-12-22-run161-local-script-gate/) supersede the held Run160 script-gate status. Owner explicitly requested this local fix. The installed approved(input) helper matches HEAD after line-ending normalization, keeping HTTP200 and exact approval/replay assertions in their original order. The query fixture now independently requires an approval challenge, owner approval, error/private_response output and replay denial. No checker or existing assertion was weakened. The unchanged scoped code gate reports PASS, exit0. Node --check reports exit0 for installed.cjs and query-credential.cjs. The scope snapshot uses current HEAD installed.cjs plus the new query fixture, excluding unrelated dirty source. These checks parse/inspect source only; no runtime tests, builds, network fixtures or cloud access. Product source compilation and installed-artifact acceptance remain deferred.


## Run 162 L4 capacity recheck

[Raw capacity records](../cloud/runs/2026-12-22-run162-l4-capacity-check/) record a recheck after owner confirmation ("kro") following the Run 161 script-gate resolution. Engine checked at HEAD fcbe7686 (with uncommitted/untracked working tree preserved) and Tools at HEAD d7549f5 (with uncommitted/untracked working tree preserved). Starting the existing authorized L4 test VM in us-central1-a and the existing alternate L4 test VM in us-central1-c both failed with `ZONE_RESOURCE_POOL_EXHAUSTED_WITH_DETAILS` (`state:STOCKOUT`). Retries stopped immediately after checking each approved zone once. `gcloud compute instances list` confirmed all four test VMs `TERMINATED` and the website `RUNNING` and untouched. No VM was created or resized, no metadata/SSH setting changed, and no remote build, database fixture, browser matrix, or model/API integration executed (`0` pass, `0` fail, full `prepare-and-check.sh` batch `NOT RUN / BLOCKED`).

## Run 163 Engine 0.4.0 VM acceptance batch and scoped fixes

[Raw evidence and scripts](../cloud/runs/2026-12-22-run163-engine040-final/) record live execution on the authorized Linux `x86_64` NVIDIA L4 test VM (`Debian GNU/Linux 13 trixie`, 23034 MiB VRAM, 31 GiB RAM, 8 vCPU, driver `620.70.06` / CUDA `13.5`, `rustc 1.100.0`, isolated Node `v22.15.0` / npm `10.9.2`, pinned `agent-browser 0.41.2`, isolated `CLUAIZ_HOME`, port `8011`, Docker PostgreSQL `15432` / MySQL `13306` / MongoDB `27017` `fixture040` with restricted `fixture040_ro` and `fixture040_rw` accounts; owner `~/.cluaiz`, port `8000`, host Postgres, and the website VM untouched; no provider API keys uploaded). Source came from Engine `main` (`8749705e` over `fcbe7686`) plus exact pending working-tree/untracked files and Tools `d7549f5` plus pending working-tree files (`777` source files hashed identically before and after builds in `local-source-hashes-lf.json` and `source-hashes-after.json`). Built and installed WASM hashes matched (`web-search`: `2b1a9c720b2c8b238ac6ec4b785faae7ad69c7ecd7a9eb0572b97389b314843f`, `http-request`: `48e5357b225b115c9e5f54a9bb6d18c9f51a3522311147ae1957b222053f0421`, Engine dev `cmd` binary: `cfc17646c663b7bc86cc75fe76d39616c3485010d12eb0ca738b4a2e0e635ea3`).

Two scoped source bugs and two environment blockers were resolved across four preserved attempts (`attempts/attempt1..3` retained alongside final `results/`):
1. **Tools test bug (fixed, passed):** `plugins/web-search/src/test_selection.rs:179` expected an HTTP mock call via `read()` for invalid CSV input rejected pre-network; switched that invalid-input assertion to `handle()` with a panic-on-host stub (`web-search-native`: `60` pass, `0` fail).
2. **Engine `bwrap` sandbox `TMPDIR` / npm cache bug (fixed, passed):** `agents/src/execution/os_sandbox.rs:243-250` mounted `--tmpfs /tmp` over `--ro-bind / /` without overriding host `TMPDIR` or `~/.npm`, causing `sql-database` and `npx` MCP launches inside Bubblewrap to fail with `EROFS` (`attempts/attempt3` `#196`, `-32010: MCP server 'sql-database' exited before answering initialize`). Added `--setenv TMPDIR /tmp`, `--setenv npm_config_cache /tmp/.npm`, `--setenv npm_config_logs_dir /tmp/.npm-logs` plus unit regression `bubblewrap_routes_temp_and_npm_cache_inside_sandbox_tmp` (`os_sandbox` unit `29` pass, `0` fail; `os_sandbox_real` `2` pass, `0` fail; live MCP `sql-database`, `sql-database-write`, `mongodb`, `mongodb-write` all initialized and ran inside `bwrap`).
3. **Harness temp filesystem and Debian 13 Node runtime:** `prepare-and-check.sh:89` hard-links `.gguf` weights into `$CLUAIZ_HOME`, which failed with `Invalid cross-device link` when `TMPDIR` defaulted to `/tmp` (`tmpfs`) (`attempts/attempt2/prepare.log`); setting `TMPDIR` on the root NVMe filesystem resolved linking without editing `prepare-and-check.sh`. Separately, Debian 13 apt `Node v20.19.2` throws `ERR_REQUIRE_CYCLE_MODULE` on `mongodb-mcp-server@3.6.0`; running under isolated `Node v22.15.0` resolved MongoDB startup (`package.json` requires `^20.19.0 || ^22.13.0 || >= 24.0.0`).

Measured results (`results/` and `probes/`):
- **Build and targeted Rust/WASM checks (`12/12` `exit 0`):** `web-search-native` `60/60`, `web-search-wasm` ok, `http-request-native` `9/9`, `http-request-wasm` ok, `engine-build` (`cargo build -p cmd`) ok in `51.50 s`, `plugin-host` (`plugins::`) `48/48`, `mcp-host` (`mcp::`) `25/25`, `automation-core` (`cluaiz-automation`) `151/151`, `automation-host` (`cross_project::`) `2/2`, `automation-http` `1/1`, `automation-database` `1/1`, `api-tools` (`cep_tools_contract`) `1/1`. Additional `os_sandbox` unit `29/29` and `os_sandbox_real` (`--ignored`) `2/2` passed.
- **Node fixture unit suites (`24/24` pass, `0` fail):** `checks.test.cjs`, `batch.test.cjs`, `stream.test.cjs`, and `connectors.test.cjs` passed once sibling `cluaiz-tools` path was symlinked (`checks.test.cjs:40` expects sibling `../cluaiz-tools`; retained initial 1-fail output in `probes/extra/node_tests.log`).
- **Live installed router (`installed.cjs` `#1..#760` pass, `#894` fail, `installed-router exit=1`):** verified all 9 `web-search` formats + CSV, `http-request` binary/multipart uploads, `credential-flow.cjs`, `query-credential.cjs`, `flows.cjs` (including 200 vs 304 conditional refresh), and `database-approval.cjs` + `database-workflow.cjs` across PostgreSQL, MySQL, and MongoDB (read, approval, tamper/replay denial, stale credential change, workflow vs CEP approval separation) through `760-models.list.json` (`#761..#893` are `approvals.list` poll snapshots during `#894`).
- **Direct DB read/cap probe (`databases.cjs` pass, `exit 0`):** PostgreSQL (`100` rows, `truncated: true`, `READONLY_VIOLATION`), MySQL (`100` rows, `truncated: true`, `READONLY_VIOLATION`), MongoDB (`100` rows, `outsideAllowlistDenied: true`) in `probes/databases/checks.json` and `probes/databases/databases_pass.log` (retaining initial `?authSource` URL-option failure from `probe_tail.sh` in `probes/databases.log`).
- **Live browser matrix (`browser.cjs` pass, `exit 0`):** `agent-browser 0.41.2` passed rendered DOM, XPath, click/wait/scroll, PNG screenshot, and `8/8` resource blocking modes (`image`, `font`, `css`, `script`, `audio`, `video`, `iframe`, `third-party`: `baseline_requests: 1`, `blocked_requests: 0` across `147` HTTP hits).
- **Live model `web_crawl` and `refund.cjs` (`mixed: PASS + FAIL`):** `phi-4-mini-instruct-gguf-Q4_K_M` (`3.8B`, inline tool template) failed `#894` (`load_tool("web-crawl")` returned `None` -> `find_tools("web search")` -> `load_tool("web-search")` -> emitted `web_search` call `{"query":"web search tools","max_results":5}`, which timed out after `120 s` awaiting approval because `installed.cjs` approves only `web_crawl` arguments). With the same built binary and installed home, `qwen3.5-4b-gguf-Q4_K_M` (`4B`, `think_mode: off`) passed the IANA `web_crawl` check (`IANA_PASS`, returning both page titles and `https://www.iana.org/about`). `refund.cjs` then failed at control line `31` (`http_status: 400`, `probes/qwen35-4b/3-refund-control.json`) because `defaultFixture()` (`refund.cjs:5`) sends unpadded `base64url` to `https://httpbingo.org/base64/...?content-type=text%2Fhtml`, which rejects unpadded input (`HTTP 400`) and HTML-escapes `<`/`>` to `&lt;`/`&gt;` whenever `?content-type=` selects HTML/XML (`probes/qwen35-4b/httpbingo_curl.log`); `refund.cjs` model `web_discover` + `web_fetch` remains `BLOCKED / NOT PROVEN` until supplied a non-escaped `QA040_REFUND_FIXTURE`.
- **CEP / OpenRPC docs contract (`3/3` + `0/1` FAIL):** `cluaiz-api --no-default-features --test cep_contract` passed `3/3`, while `--test cep_docs` failed `1/1` (`test_cep_docs_match_the_registry`): concurrent uncommitted `tools.call` settings changes left `docs/api/cep/agents-tools/tools/tools.call.md` missing the `settings` parameter section (captured in `probes/extra/tools_call_doc.diff` without modifying the concurrent doc).
- **Unavailable / Not Run platforms and scope:** Windows, macOS, ARM builds and runtime acceptance (`NOT RUN`; Linux `x86_64` L4 only), real external OAuth/cookie/signed provider integration (`NOT RUN`), and `prepare-and-check.sh` single-pass exit `0` through `refund.cjs` (`BLOCKED` on `defaultFixture()`). The L4 VM was kept `RUNNING` at run end per explicit owner instruction pending follow-up review.
