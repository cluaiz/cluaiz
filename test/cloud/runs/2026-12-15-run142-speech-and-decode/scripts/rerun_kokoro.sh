#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:/usr/local/cuda/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r142"
RES="$R/results"
HOME_SP="$R/home_speech"
KOKORO_CFG="$HOME_SP/models/tts/onnx-community-kokoro-82m-v1.0-onnx-UINT8/config.json"
if [ ! -f "$KOKORO_CFG" ]; then
  KOKORO_CFG=$(find "$HOME_SP/models/tts" -name 'config.json' -iname '*kokoro*' -o -path '*kokoro*/config.json' | head -n1 || true)
fi
echo "KOKORO_CFG=$KOKORO_CFG"

cd "$R/src"
CLUAIZ_HOME="$HOME_SP" \
CLUAIZ_TTS_TEST_PACKAGES=$(python3 -c 'import json,sys; print(json.dumps([sys.argv[1]]))' "$KOKORO_CFG") \
CLUAIZ_TTS_TEST_TEXT="Hello from the Cluaiz engine." \
CLUAIZ_TTS_TEST_OUTPUT="$RES/tts_test_out" \
  cargo test --release -p onnx-engine --test media_integration -- --ignored real_installed_tts_packages_produce_nonempty_waveforms --nocapture > "$RES/test_tts_waveforms_kokoro_rerun.log" 2>&1
EC=$?
echo "EXIT_test_tts_waveforms_kokoro_rerun=$EC" | tee -a "$RES/exit_codes.txt"
cat "$RES/test_tts_waveforms_kokoro_rerun.log"
