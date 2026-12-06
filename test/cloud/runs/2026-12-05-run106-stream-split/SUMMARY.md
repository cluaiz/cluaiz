# Run 106 (2026-12-05): the native/stream split changes no output

`engine/llama/src/native/stream.rs` (1,714 lines, one function of 1,500) was split into a folder
module: `mod.rs` (module list and the two entry points, 54 lines) and one file per part, none over
340 lines: `request.rs`, `thinking.rs`, `template.rs`, `fit.rs`, `prefill.rs`, `constraints.rs`,
`decode.rs`, `context_shift.rs`, `mtp_guard.rs`, `output.rs`, `sequence.rs`, `run.rs`. Proof that
nothing changed: the same 14 fixed cases, temperature 0 and seed 42, before and after, compared field
by field (`scripts/compare.py`: text, reasoning, tool calls, finish reason, token counts, context
report; tokens/s printed beside).

Cases (`scripts/golden.py`, isolated `CLUAIZ_HOME`, port 8011): thinking on (Qwen3-0.6B, 1,113 tokens),
thinking off, a client tool (auto and `tool_choice: required`), a JSON schema, request `stop`
strings, a 256-token paragraph, an image (Qwen3.5-0.8B), two session turns and a third after a restart
(saved KV restored: `cache_n` 38), MTP (`CLUAIZ_MTP=on`, Qwen3.5-2B-MTP: 126 of 192 guesses kept), a
60-turn chat in a 1,024-token context (62 messages dropped), and an answer past the context (511
tokens shifted).

## Result (GCP `e2-standard-8`, CPU, release builds of commit 3fe21415 and llama.cpp fork 96b0cfb2)

| Comparison | Result | Raw |
|---|---|---|
| before vs before (two runs of the old code) | ALL SAME | `raw/vm_cpu/compare_before_before.out` |
| before vs after the split | ALL SAME | `raw/vm_cpu/compare_before_after.out` |
| after vs after (two runs of the split) | ALL SAME | `raw/vm_cpu/compare_after_after.out` |

Tokens per second before / after, first run each: thinking on 49.7 / 51.9, paragraph 66.2 / 66.3,
image 39.8 / 42.6, MTP 20.9 / 20.7, history drop 46.0 / 39.2, context shift 43.5 / 44.3; two runs of
the same build differ as much (session turn 1: 40.5 and 66.0 for the old code).

Unit tests of `llama-engine` after the split (laptop): 30 passed, 3 ignored.

## The laptop runs

`raw/golden_before_cpu_*` and `raw/golden_before_gpu_*` (laptop, RTX 3050, debug build): two runs each
of the old code, ALL SAME with each other. `raw/golden_after_cpu.json` was built after another commit
moved the llama.cpp fork to upstream b13004 (a1041d66): the MTP case's `reasoning` field became `""`
instead of absent (`raw/mtp_stream_after.txt`: the stream now starts with a reasoning delta of two
newlines). The VM comparison above holds the llama.cpp commit fixed and shows the split does not cause
it; the change comes with the fork update.

## Not run

- The L4 comparison: the project's GPU quota is one GPU and it was in use by another run
  (`cluaiz-32gb`); the local laptop GPU runs above are of the old code only.
- At HEAD (fork b13004): the Linux CPU build failed to link (`common_peg_parser_builder::token`,
  `jinja::string::all_parts_are_input` undefined), so this run used the commit before the fork update.
  Correction (run 109, 2026-12-06): that failure came from a stale target folder on the VM. HEAD with
  fork b13004 built and linked on Linux from a clean folder in run 109 (first pass; the kept
  `2026-12-06-run109-tool-parse/results/build_a.out` is a later build in the same folder, exit 0).

## Rerun

`bash scripts/run106_vm.sh` on a VM with the repo at the base commit and `split_new.tgz` (the stream
folder and these scripts) in the home folder.
