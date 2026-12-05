# Fork sync notes: cluaiz/llama.cpp to upstream b13004 (2026-12-05)

## What was merged

| Item | Value |
|---|---|
| Fork branch before | `cluaiz-main` at `96b0cfb2d` (2026-11-24); upstream side of its last merge `e574a17b0` (2026-11-15) |
| Upstream merged | tag `b13004`, commit `a105b1924` (2026-12-05, "qwen4exp : MTP eh_proj as one matmul over all streams and tokens (#33702)"), 597 commits after `e574a17b0` |
| Result | merge commit `066fed9d2` on `merge-upstream-2026-12-05`, no conflicts. `git diff --stat b13004 HEAD` lists the same 12 fork files as before the merge (CLUAIZ_PATCHES.md, common/chat.{h,cpp}, include/llama-cluaiz.h, src/CMakeLists.txt, src/llama-cluaiz-{load,prefetch}.{h,cpp}, src/llama-kv-cache.cpp, src/llama-model-loader.cpp, src/llama-moe-cache.cpp) |
| Unmerged fork branches | none: `master`, `merge-upstream-2026-11-15`, `origin/master` and `origin/cluaiz-main` are all 0 commits ahead of `cluaiz-main` (checked 2026-12-05). The cherry-pick branch `cluaiz-qwen4` (`df55e6e67`, PR #33626 alone) was replaced by this merge and is not used |

## Fork patches carried (CLUAIZ_PATCHES.md) and their state after the merge

| Patch | Upstream lines it touches | After the merge |
|---|---|---|
| 1. MoE expert prefetch (`a2d0fbed9`, `96b0cfb2d` Windows ask-once) | `src/llama-moe-cache.cpp` call in `impl::copy()`, `src/CMakeLists.txt` | call still at `llama-moe-cache.cpp:937`; upstream changed this file by 151 lines (#33133 experts selected on another backend), the names the call uses (`backend`, `l.experts`, `fills`, `cpu`) are unchanged; run 107 logs `llama_cluaiz_moe_prefetch: on, at most 4547 MiB per MoE cache upload` and `first prefetch: 246 ranges, 245016 KiB` |
| 2.1 Chat C ABI (`d81e1b3ff`, `44cf982da`, `17d1465f0`) | appended blocks in `common/chat.{h,cpp}` | blocks intact; the Engine built and rendered chats with them (run 107) |
| 2.2 M-RoPE KV shift (`447ab54f6`) | `src/llama-kv-cache.cpp` three places | still at lines 620 and 670 and in `get_can_shift` |
| 3. Load prefetch skip (`776d4c994`) | `src/llama-model-loader.cpp` one call | still at `llama-model-loader.cpp:1614` |

## Upstream changes that touch the Engine

| Change | Effect on the Engine | Done |
|---|---|---|
| `common_chat_tool_choice_parse_oaicompat(json, tools)` (was a string) | `engine/llama/src/ffi/chat_bridge.cpp` failed to compile | the bridge passes the raw `tool_choice` and the parsed tools, as `tools/server/server-common.cpp:1689` does (Engine commit `d4d6542a`) |
| `mtmd_gen_audio_info.n_channels`; `mtmd_helper_gen_audio_inp` gained `speaker_ref_text`, `speed`, `loudness`, `cfg_scale`, `flow_steps` | hand-written mirrors in `engine/llama/src/ffi/mtmd.rs` would read the wrong offsets | fields added (Engine commit `a1041d66`); `native/speech.rs` fills the rest from `mtmd_helper_gen_audio_inp_default()` |
| `llama.h`: `llama_batch_get_one`, `llama_batch_init/free`, `llama_decode`, `llama_encode` marked deprecated in favour of `llama_batch_ext` / `llama_process` (#32306, #32356) | still exported; compile warnings only | not migrated (separate task) |
| `llama_model_quantize_params` gained fields; `llama_model_meta_arr_n/str` added | not mirrored by the Engine | nothing |
| Qwen4 (`qwen4exp` tokenizer `qwen4`, #33626; MTP eh_proj #33702) | Qwen4-35B-A3B loads | run 107 |
| MoE cache: reserve graph nodes (#32636), experts on another backend (#33133), duplicate expert ids on CUDA (#32505) | the fork's MoE cache path runs on the new code | run 107 regression |

Other notable upstream changes in the range: new models (MiniCPM5 MoE, Apertus v1.5, Ergo, clef-omni, RAON-1, Domyn Edge, Zaya1), new TTS/audio models in mtmd (Kokoro, Fish S2, YuE2, VoxCPM2, Minimax-Music3, tiny-voca, Hibiki duplex), CUDA fusions (top-k MoE weight norm, NORM+MUL), KV cache SWA cell reuse (#32309), and the batch API migration.

## Checks (run 107, NVIDIA L4, see SUMMARY.md)

- Engine release build (`cargo build -p cmd --release`): passes after the chat bridge change.
- Run 89 case (Qwen3-30B-A3B Q4_K_M, 8 GB VRAM free, 12 GB RAM cgroup, page cache dropped): same plan and MoE cache (4544.65 MiB, 80% CPU share), prefetch on; the four prompts at or above run 89's numbers on this VM.
- Qwen3 client tool call: parsed (`get_weather`, `{"city":"Paris"}`).
- Dense model (phi-4-mini Q4_K_M): loads, pp512 6265 t/s, tg128 91.6 t/s.
- Qwen4-35B-A3B: loads full GPU and with SSD streaming.
