# Run 142 (2026-12-15): speech packages, answer-speed comparison and pushed main (`61929a2b`)

- **Machine:** `cluaiz-32gb` (`us-central1-c`, `g2-standard-8`, 8 vCPU, 31 GiB RAM, Debian GNU/Linux 13 trixie, kernel `6.12.118+deb13-cloud-amd64`), NVIDIA L4 (23034 MiB VRAM, driver `620.70.06`, CUDA UMD `13.5`).
- **Source:** GitHub `cluaiz/cluaiz` `main` at `61929a2bcc083e6c7c2aaaa01d68d1d360423f8a` (`git -C engine/llama rev-parse HEAD` = `61929a2bcc083e6c7c2aaaa01d68d1d360423f8a`; `git -C engine/llama/llama.cpp rev-parse HEAD` = `066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5`).
- **Build:** `cargo build -p cmd --release` (CUDA), exit `0`, finished in `39m 38s`, binary SHA-256 `2acafbc13f59c0963fd55da23c60090f36684c08e241d09213fb3d4a91dfb377`.
- **Standalone `llama-server` builds:** `a2d0fbed9659499ec8440c2bc1e2fdce855bfb99` (SHA-256 `777bd3533fed19b491683dda017b9b4daed8623184875e18e128592a4dd1d2cd`) and `066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5` (SHA-256 `fd36a326fabc7a51c0b0dd2c71bdb5467682c88466fe086b191000a737fe59c2`), both built with `cmake -B build -DGGML_CUDA=ON && cmake --build build --target llama-server -j8` (`exit 0`).
- **Isolation:** every Engine server used `CLUAIZ_PORT=8011` and an isolated `CLUAIZ_HOME`.
- **Models used:** `onnx-community/Kokoro-82M-v1.0-ONNX:uint8` (`kokoro-82m-v1.0-onnx-UINT8`), `Edge0-AI/Audio8_TTS` (pull blocked), `qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M`.
- **VM hours:** ~3.60 hours (`08:30Z` to `12:06Z`, ~$3.24 at $0.90/hour); `cluaiz-32gb` stopped (`TERMINATED`) at completion.

| # | Test | Result | Key numbers | Raw file |
|---|---|---|---|---|
| 1 | A1 pull Kokoro (`onnx-community/Kokoro-82M-v1.0-ONNX:uint8`) | PASS | exit `0`, Registered ID `kokoro-82m-v1.0-onnx-UINT8` | `results/pull_kokoro.txt` |
| 2 | A1 pull Audio8 (`Edge0-AI/Audio8_TTS`) | BLOCKED | exit `1` on initial attempt and after 15m retry (`Gated Model Authentication Required`) | `results/pull_audio8.txt`, `results/pull_audio8_retry.txt` |
| 3 | A2 HTTP `/v1/audio/speech` (Kokoro) | PASS | HTTP `200`, `kokoro.wav` `217,864` bytes, `4.537917` s (`soxi -D`) | `results/speech_http.json`, `results/kokoro.wav` |
| 4 | A2 HTTP `/v1/audio/speech` (Audio8) | BLOCKED | pull failed (`AID` empty; fallback request used Kokoro and returned identical `217,864` bytes) | `results/speech_http.json` |
| 5 | A3 `real_installed_tts_packages_produce_nonempty_waveforms` (Kokoro `onnx/model_uint8.onnx`) | FAIL | exit `101`, `File at .../onnx-community-kokoro-82m-v1.0-onnx-UINT8/onnx/model_uint8.onnx does not exist` (folder slug typo) | `results/test_tts_waveforms.log` |
| 6 | A3 `real_installed_tts_packages_produce_nonempty_waveforms` (rerun with `kokoro-82m-v1.0-onnx-UINT8/config.json`) | FAIL | exit `101`, `Load model from .../config.json failed: Protobuf parsing failed.` | `results/test_tts_waveforms_kokoro_rerun.log` |
| 7 | A3 `test_native_audio8_pcm_chunks_recovery_and_cancellation` | BLOCKED | exit `101`, `Audio8 package requires a supported asset manifest` (model pull blocked) | `results/test_audio8_native.log` |
| 8 | A3 `actual_pronunciations_fit_installed_model_symbols` | FAIL (script path) | exit `101`, `CLUAIZ_TTS_TEST_MODEL` pointed to non-existent folder `onnx-community-kokoro-82m-v1.0-onnx-UINT8` instead of `kokoro-82m-v1.0-onnx-UINT8` | `results/test_kokoro_symbols.log` |
| 9 | A3 `test_long_sentence_model_token_counts` | FAIL (script path) | exit `101`, same `CLUAIZ_TTS_TEST_MODEL` folder mismatch | `results/test_kokoro_tokens.log` |
| 10 | B Speed A/B (`4 runs x 3 sequential rounds`) | PASS | Engine `0.2.0 -> 61929a2b`: `19.08 -> 17.79 t/s` (`-6.8%`); `llama-server a2d0fbed -> 066fed9d`: `15.41 -> 13.67 t/s` (`-11.3%`) | `results/ab/`, `results/llama_server_flags.txt` |
| 11 | C `cargo test --release -p cluaiz-agents` | PASS | `307 passed; 0 failed; 6 ignored`; `test_a_queued_message_is_kept_once_when_its_position_file_fails ... ok` | `results/test_agents.log` |
| 12 | C `cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture` | PASS | `2 passed; 0 failed` (`git_hooks_are_read_only`, `real_confinement`) | `results/test_os_sandbox_real.log` |

## Part A: Speech (`Kokoro` and `Audio8`)

- **Kokoro HTTP (`A2`):** `POST /v1/audio/speech` with `{"model":"kokoro-82m-v1.0-onnx-UINT8","input":"Hello, this is a short speech test from the Cluaiz engine.","voice":"default"}` returned HTTP `200`, JSON `status: "success"`, WAV size `217,864` bytes, duration `4.537917` seconds (`soxi -D`, 24000 Hz, 1 channel, `108,910` samples). Raw file: `results/speech_http.json`, `results/kokoro.wav`.
- **Audio8 pull (`A1` & 15m retry):** Both `pull_audio8.txt` and `pull_audio8_retry.txt` failed (`exit 1`) with `[Gated Model Authentication Required] Repository 'Edge0-AI/Audio8_TTS' is gated on Hugging Face`. Without an `HF_TOKEN` on the VM, Audio8 A1, A2 HTTP, and A3 native Audio8 tests are blocked.
- **Engine tests (`A3`):**
  - Rerun of `real_installed_tts_packages_produce_nonempty_waveforms` with `CLUAIZ_TTS_TEST_PACKAGES='["/home/<user>/r142/home_speech/models/tts/kokoro-82m-v1.0-onnx-UINT8/config.json"]'` failed (`exit 101`) with `Protobuf parsing failed` because `load_audio_package` forwards `primary` directly to the ONNX graph loader.
  - `actual_pronunciations_fit_installed_model_symbols` and `test_long_sentence_model_token_counts` failed (`exit 101`, `unwrap()` panic at `rules_g2p.rs:635` and `tts_router.rs:618`) because `phase2_speech_and_ab.sh` passed `onnx-community-kokoro-82m-v1.0-onnx-UINT8` instead of `kokoro-82m-v1.0-onnx-UINT8`.

## Part B: Answer-speed comparison (`Qwen3-30B-A3B-Instruct-2507 Q4_K_M`)

All four runs ran sequentially (3 rounds each), with free VRAM held near 8 GB by `vram_hog.py 0 8` (`took 13.90 GB`), `MemoryMax=12288M` + `MemorySwapMax=0`, `drop_caches` before every round, `-c 16384`, and the same 792-token `long` prompt (`max_tokens = 128`, `temperature = 0`, thinking disabled). Standalone `llama-server` flags (`results/llama_server_flags.txt`): `-ngl -1 --n-cpu-moe 48 --moe-cache-mib 4545 --moe-cache-cpu-share 0.8 -c 16384 -b 512 -ub 512 -t 4 -tb 4 -fa auto -np 1 --host 127.0.0.1 --port 8011`.

| Run | Mean load_ms | Mean first-token / prompt time (ms) | Mean answer t/s | Individual rounds (t/s) | Answer len (chars) |
|---|---:|---:|---:|---|---:|
| 1. Engine `0.2.0` (`2adeac02`) | 201,040.7 | 67,713.0 | 19.08 | 19.04, 19.18, 19.03 | 668 |
| 2. Engine `61929a2b` (`2acafbc1`) | 112,165.0 | 79,381.0 | 17.79 | 17.77, 17.77, 17.83 | 634 |
| 3. `llama-server` at `a2d0fbed` (`777bd353`) | N/A | 205,254.6 | 15.41 | 15.38, 15.62, 15.25 | 668 |
| 4. `llama-server` at `066fed9d` (`fd36a326`) | N/A | 203,760.9 | 13.67 | 13.66, 13.66, 13.69 | 634 |

*(Note: `models.load` returned an async task object in `0.024-0.026 s`, so the actual model load happened inside the first chat call and is recorded in `usage.model_load_ms` separately from `time_to_first_token_ms`.)*

**Conclusion:** `llama-server` (`3 -> 4`, `a2d0fbed -> 066fed9d`) dropped by **-11.3%** (`15.41 -> 13.67 t/s`), matching the Engine's **-6.8%** drop (`19.08 -> 17.79 t/s`), along with the exact same generated-text length shift (`668 -> 634` chars). The decode-speed regression comes from the **`llama.cpp` update (`a2d0fbed -> 066fed9d`)**, not from Engine code; no Engine fix is indicated. All Engine and `llama-server` logs are saved whole in `results/ab/`.

## Part C: Pushed `main` (`61929a2b`)

- `cargo test --release -p cluaiz-agents` (`results/test_agents.log`): `296 + 11 = 307 passed; 0 failed; 6 ignored`. Confirmed `test memory::outbox::tests::test_a_queued_message_is_kept_once_when_its_position_file_fails ... ok`.
- `cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture` (`results/test_os_sandbox_real.log`): `2 passed; 0 failed` (`git_hooks_are_read_only`, `real_confinement`).

## Bugs found

1. **`media_integration` vs `load_audio_package` nested Kokoro directory contract:**
   - Locations: `engine/onnx/tests/media_integration.rs:50`, `engine/onnx/src/media.rs:141-143`.
   - Error (with `onnx/model_uint8.onnx`): `primary.parent()` resolves to `.../onnx` instead of the package root containing `tokenizer.json` and `voices/`.
   - Error (with `config.json`, `results/test_tts_waveforms_kokoro_rerun.log`): `Load model from /home/<user>/r142/home_speech/models/tts/kokoro-82m-v1.0-onnx-UINT8/config.json failed: Protobuf parsing failed.` because `load_audio_package` passes `primary` directly to the ONNX graph loader.

## Open

- `Edge0-AI/Audio8_TTS` pull, Audio8 `/v1/audio/speech`, and Audio8 native ONNX tests remain blocked (`Gated Model Authentication Required` without `HF_TOKEN`).
- `actual_pronunciations_fit_installed_model_symbols` and `test_long_sentence_model_token_counts` failed on a script folder-name typo (`onnx-community-kokoro-82m-v1.0-onnx-UINT8` vs actual `kokoro-82m-v1.0-onnx-UINT8`) and were not re-run before VM shutdown.
- `llama-server` (`a2d0fbed` and `066fed9d`) prompt eval ran ~204 s (`~3.9 t/s`) vs Engine `68-79 s` (`~10-12 t/s`), likely due to default `mmap` / loader flags vs Engine's `load_mode` configuration.
- Large raw file (> 1 MB): `results/speech_server.log` (`1,873,396` bytes).

## How to rerun

Use `scripts/phase1_build_and_pull.sh` and `scripts/phase2_speech_and_ab.sh` on `cluaiz-32gb` (`us-central1-c`, Debian 13, NVIDIA L4) with `CLUAIZ_PORT=8011` and isolated `CLUAIZ_HOME` directories, substituting `kokoro-82m-v1.0-onnx-UINT8` for `KOKORO_DIR` and supplying `HF_TOKEN` only if testing gated Hugging Face repos in a non-shared environment.

## Review note (2026-12-15)

- The Audio8 id in the brief was wrong. `Edge0-AI/Audio8_TTS` is the GitHub source repository, not a
  Hugging Face model. Hugging Face answered 401 for the name, and the Engine called every 401 "gated".
  The pull now says "gated" only for `X-Error-Code: GatedRepo` (commit `b8d9c2fa`). The Hugging Face
  model is `Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4`.
- "Bugs found" item 1 is not an Engine bug. The brief gave the wrong Kokoro path: the package is flat,
  and the test takes the `.onnx` file, never `config.json`. With the right paths all four speech tests
  passed in [Run 142b](../2026-12-15-run142b-speech-rerun/SUMMARY.md).
