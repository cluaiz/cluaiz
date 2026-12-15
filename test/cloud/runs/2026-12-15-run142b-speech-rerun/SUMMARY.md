# Run 142b (2026-12-15): speech rerun on CPU VM at commit `04c41fdf`

- **Machine:** `cluaiz-r104` (`us-central1-a`, `e2-standard-8`, 8 vCPU, 31 GiB RAM, Ubuntu 24.04.5 LTS, kernel `7.0.0-1021-gcp`, CPU only).
- **Source:** GitHub `cluaiz/cluaiz` `main` at `04c41fdf50199eb558b3fe49e1cdb79e793e4280` (`engine/llama/llama.cpp` submodule `066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5`).
- **Build:** `cargo build -p cmd --release --no-default-features`, exit `0`, finished in `15m 23s`, binary SHA-256 `dfff934578176f8ab7530e730111a48397cd5be0801060be3c83b9d8779fc527`.
- **Isolation:** server ran on `CLUAIZ_PORT=8011` with isolated `CLUAIZ_HOME=/home/<user>/r142b/home_speech`.
- **Models used:** `onnx-community/Kokoro-82M-v1.0-ONNX:uint8` (`kokoro-82m-v1.0-onnx-UINT8`) and `Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4` (`audio8-tts-preview-0.6b-onnx-int4`).
- **VM hours:** ~1.05 hours (`14:48Z` to `15:52Z`, e2-standard-8 CPU VM); `cluaiz-r104` stopped (`TERMINATED`) at completion.

## Resolved paths (read dynamically from `results/tts_layout.txt`)

- `KOKORO_DIR`: `/home/<user>/r142b/home_speech/models/tts/kokoro-82m-v1.0-onnx-UINT8`
- `KOKORO_ONNX`: `/home/<user>/r142b/home_speech/models/tts/kokoro-82m-v1.0-onnx-UINT8/model_uint8.onnx`
- `AUDIO8_DIR`: `/home/<user>/r142b/home_speech/models/tts/audio8-tts-preview-0.6b-onnx-int4`
- `AUDIO8_ONNX`: `/home/<user>/r142b/home_speech/models/tts/audio8-tts-preview-0.6b-onnx-int4/slow_ar_int4.onnx`
- `AUDIO8_ID`: `audio8-tts-preview-0.6b-onnx-int4`

| # | Test | Result | Key numbers | Raw file |
|---|---|---|---|---|
| 1 | Pull Kokoro (`onnx-community/Kokoro-82M-v1.0-ONNX:uint8`) | PASS | exit `0`, Registered ID `kokoro-82m-v1.0-onnx-UINT8` (flat layout) | `results/pull_kokoro.txt` |
| 2 | Pull Audio8 (`Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4`) | PASS | exit `0`, 8 files downloaded, Registered ID `audio8-tts-preview-0.6b-onnx-int4` | `results/pull_audio8.txt`, `results/tts_layout.txt` |
| 3 | HTTP `POST /v1/audio/speech` (Audio8) | PASS | HTTP `200`, `340,012` bytes, `3.854512` s (`soxi -D`, 44100 Hz, 1 ch, 169,984 samples) | `results/audio8_http.json`, `results/audio8.wav` |
| 4 | `real_installed_tts_packages_produce_nonempty_waveforms` (`Kokoro` + `Audio8`) | PASS | `1 passed; 0 failed` (`tts-0.wav`: 57,000 samples @ 24000 Hz; `tts-1.wav`: 88,064 samples @ 44100 Hz; 23.85 s) | `results/test_tts_waveforms.log`, `results/tts_test_out/` |
| 5 | `test_native_audio8_pcm_chunks_recovery_and_cancellation` | PASS | `1 passed; 0 failed` (4 chunks, 83,968 samples @ 44100 Hz in 12.005 s; cancel + speed 1.5 recovery ok; 34.09 s) | `results/test_audio8_native.log`, `results/audio8_out/` |
| 6 | `actual_pronunciations_fit_installed_model_symbols` (`Kokoro`) | PASS | `1 passed; 0 failed`, all checked words had `missing_symbols=0` (0.01 s) | `results/test_kokoro_symbols.log` |
| 7 | `test_long_sentence_model_token_counts` (`Kokoro`) | PASS | `1 passed; 0 failed`, `unchunked_tokens=901`, `chunk_count=15` (0.00 s) | `results/test_kokoro_tokens.log` |

## Bugs found

None in Run 142b.

## Open

- Large raw file (> 1 MB): `results/speech_server.log` (`2,438,223` bytes).
- Not committed locally per brief instruction.

## How to rerun

Run `scripts/run142b.sh` on `cluaiz-r104` (`us-central1-a`, `e2-standard-8`) with `CLUAIZ_PORT=8011` and an empty `CLUAIZ_HOME`, resolving all paths from `results/tts_layout.txt`.
