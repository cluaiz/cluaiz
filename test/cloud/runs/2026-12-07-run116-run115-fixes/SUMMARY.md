<!-- name: Run 116: the four run 115 fixes on a CPU VM
description: End-to-end checks of the run 115 fixes (eventfd leak, registry read during a write, MTP with slots, parallel tool calls) on the CPU VM cluaiz-mu-cpu. -->

# Run 116: the four run 115 fixes (2026-12-07)

Machine: Google Cloud `e2-standard-4` (4 vCPU, 16 GB), Ubuntu 24.04, VM `cluaiz-mu-cpu`, stopped after the run
(`TERMINATED`). Source: branch `feat/key-security` with the fixes (f5ab699d, aefe79de, f4119b14, cdee9e8b, and
c9100363, found in this run), checked out in the run 114 worktree on the VM. Build: `cargo build -p cmd --release
--no-default-features` (the CPU build): 7 min 45 s, later rebuilds 6 min 55 s, peak 2.6 GB (`results/build.log`,
last build). Home `~/r116/home`, port 8011. Models: Qwen3-0.6B and Qwen3-1.7B Q4_K_M (run 112's files),
Qwen3.5-2B-MTP Q4_K_M (`unsloth/Qwen3.5-2B-MTP-GGUF`, pulled, `results/pull.out`). Driver: `scripts/run116.sh <step>`,
checks: `scripts/check116.py`. Usernames in logs replaced with `<user>`.

## Results

| Fix | Check | Result | Raw |
|---|---|---|---|
| 1. eventfd per request (one NVML session per process) | 500 chat + 500 tool requests one at a time, slots 4 | PASS: eventfd 1 -> 1, descriptors 11 -> 11, 0 errors | `fd.out` |
| 1. same, build before the fixes | 100 chat + 100 tool requests | eventfd 1 -> 1: the CPU build does not leak either (no NVML on this VM), so this run does not prove fix 1 | `oldfd.out` |
| 2. registry read during a write | 50 model switches at once (Qwen3-0.6B <-> 1.7B), 4 users, a file added and removed in the 0.6B folder every 20 ms (each change makes the next registry read write it again) | PASS: registry fields (`huggingface_repo`, quantization, main file) the same before and after, 0 `.broken-*` or `.tmp` files, 0 "could not be read" lines. The switches that lost the race got the designed "changed before execution; retry" or "No model loaded" answer (49 of 50) | `switch.out` |
| 2. same, build before the fixes | same | also PASS (0 warnings): this load did not make two writes meet; the race is shown by the unit test below | `oldswitch.out` |
| 3. MTP model, slots 4 | one request alone, then 4 at once, 200 tokens each, `CLUAIZ_MTP=on` | PASS after c9100363: 4 together in 58.2 s, 13.7 t/s total (one alone 25.55 s; 4 one after the other would be 102.2 s). The first drafts, the other 3 share steps (6 `[Batch]` lines) | `mtp.out`, `server_mtp.log` |
| 4. parallel tool calls | "weather in Paris and in Tokyo", Qwen3.5-2B-MTP, temperature 0, seeds 1-5 | PASS: `parallel_tool_calls: true` 5 / 5 answers with two calls (Paris, Tokyo), `finish_reason` `tool_calls`; field absent 0 / 5 (one call, llama-server's default) | `tools.out` |

## MTP: three attempts

1. With f4119b14 only (`Queue::alone`): FAIL, 4 together 101.2 s, 7.9 t/s, 0 `[Batch]` lines (`pipeline.log`). The
   server log showed why: the other three requests stopped in preflight until the first ended. A request running alone
   holds the session lock and the DNA lock to its end, and preflight took both (`get_thinking_tags`,
   `model_description`, `is_model_loaded*`).
2. Session lock no longer taken there: 75.1 s, 10.7 t/s, 4 `[Batch]` lines; the second request still ran alone because
   its preflight waited 26,361 ms on the DNA lock in `get_thinking_tags` (`mtp_attempt2_alone_lock_fix.out`,
   `server_mtp_attempt2.log`).
3. Thinking tags and model description copied at load (c9100363): the result in the table.

## Unit tests (Windows 11, this branch)

- `cargo test -p cluaiz-models --lib registry`: 8 passed, including `readers_during_writes_always_see_a_whole_registry`
  (4 writer threads x 100, 4 reader threads x 200). With the old shared `model_registry.json.tmp` name put back, the
  same test fails (writer threads panic at `installed_state_tests.rs:210`).
- `cargo test -p llama-engine --no-default-features --lib -- batch::tests stream::request`: 4 passed, including
  `only_one_request_runs_alone_and_the_next_queues_for_shared_steps`.
- `cargo test -p cluaiz-agents --lib turn::`: 18 passed, including `parallel_client_functions_all_end_the_turn_together`.
- Not run: the `cluaiz-api` suite (it builds both native backends), which holds `every_whole_block_is_read_in_order`,
  and `cluaiz-hw`'s `live_readings_leave_no_descriptor_open` on Linux with an NVIDIA driver.

## Not done

- Fix 1 is not proven end to end: the leak needs an NVIDIA driver; not rerun on the L4 VM.
- The run 115 switch to the split MoE (the case that lost the registry) was not repeated (GPU model).
- MTP shared steps on the GPU MoE (run 115's ladder) not rerun.
