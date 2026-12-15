#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:/usr/local/cuda/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r142"
RES="$R/results"
SRC="$R/src"
BIN="$SRC/target/release/cluaiz"
HOME_SP="$R/home_speech"

export CLUAIZ_HOME="$HOME_SP"
export CLUAIZ_PORT=8011

"$BIN" pull Edge0-AI/Audio8_TTS 2>&1 | tr '\r' '\n' > "$RES/pull_audio8_retry.txt"
EC_PULL=${PIPESTATUS[0]}
echo "EXIT_pull_audio8_retry=$EC_PULL" >> "$RES/exit_codes.txt"
tail -n 12 "$RES/pull_audio8_retry.txt"

if [ "$EC_PULL" -eq 0 ]; then
  ls -lR "$HOME_SP/models/tts" > "$RES/tts_layout_after_retry.txt" 2>&1 || true
  AID=$(grep -ao 'Registered ID: *[^ ]*' "$RES/pull_audio8_retry.txt" | awk '{print $NF}' | tail -n1)
  echo "AID_RETRY=$AID"

  "$BIN" -vv serve > "$RES/speech_server_audio8_retry.log" 2>&1 &
  SPID=$!
  for _ in $(seq 1 120); do
    curl -sf -m 2 http://127.0.0.1:8011/health >/dev/null && [ -f "$HOME_SP/session.token" ] && break
    sleep 1
  done
  python3 -c '
import json, base64, pathlib, subprocess, sys, urllib.request, urllib.error, wave
port, home, aid, out = 8011, pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])
tok = (home / "session.token").read_text().strip()
def post(path, body):
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", json.dumps(body).encode(), {"Content-Type": "application/json", "Authorization": f"Bearer {tok}"})
    try:
        with urllib.request.urlopen(req, timeout=600) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()
code, raw = post("/v1/audio/speech", {"model": aid, "input": "Hello, this is a short speech test from the Cluaiz engine.", "voice": "default"})
res = {"model": aid, "voice": "default", "http_code": code, "raw_bytes": len(raw)}
if code == 200:
    obj = json.loads(raw.decode())
    uri = (obj.get("output") or {}).get("audio_data", "")
    wb = base64.b64decode(uri.split(",", 1)[1])
    wp = out / "audio8.wav"
    wp.write_bytes(wb)
    soxi = subprocess.run(["soxi", "-D", str(wp)], capture_output=True, text=True).stdout.strip()
    res["wav_bytes"] = len(wb)
    res["duration_s_soxi"] = soxi
else:
    res["error"] = raw.decode("utf-8", errors="replace")
(out / "audio8_http_retry.json").write_text(json.dumps(res, indent=2) + "\n")
print(json.dumps(res, indent=2))
' "$HOME_SP" "$AID" "$RES" > "$RES/audio8_http_retry.out" 2>&1
  echo "EXIT_audio8_http_retry=$?" >> "$RES/exit_codes.txt"
  kill -TERM "$SPID" 2>/dev/null || true
  wait "$SPID" 2>/dev/null || true

  AUDIO8_DIR="$HOME_SP/models/tts/$AID"
  [ -d "$AUDIO8_DIR" ] || AUDIO8_DIR=$(find "$HOME_SP/models/tts" -maxdepth 2 -type d -iname '*audio8*' | head -n1)
  AUDIO8_ONNX="$AUDIO8_DIR/slow_ar_fp16.onnx"
  printf 'Hello from the Cluaiz engine.\n' > "$R/tts_sentence.txt"
  cd "$SRC"

  CLUAIZ_HOME="$HOME_SP" \
  CLUAIZ_AUDIO8_PACKAGE="$AUDIO8_DIR" \
  CLUAIZ_TTS_TEXT_FILE="$R/tts_sentence.txt" \
  CLUAIZ_TTS_OUT_DIR="$RES/audio8_out" \
    cargo test --release -p onnx-engine --lib -- --ignored test_native_audio8_pcm_chunks_recovery_and_cancellation --nocapture > "$RES/test_audio8_native_retry.log" 2>&1
  echo "EXIT_test_audio8_native_retry=$?" >> "$RES/exit_codes.txt"

  CLUAIZ_HOME="$HOME_SP" \
  CLUAIZ_TTS_TEST_PACKAGES=$(python3 -c 'import json,sys; print(json.dumps([sys.argv[1]]))' "$AUDIO8_ONNX") \
  CLUAIZ_TTS_TEST_TEXT="Hello from the Cluaiz engine." \
  CLUAIZ_TTS_TEST_OUTPUT="$RES/tts_test_out" \
    cargo test --release -p onnx-engine --test media_integration -- --ignored real_installed_tts_packages_produce_nonempty_waveforms --nocapture > "$RES/test_tts_waveforms_audio8_retry.log" 2>&1
  echo "EXIT_test_tts_waveforms_audio8_retry=$?" >> "$RES/exit_codes.txt"
fi
echo "RETRY_AUDIO8_DONE=$EC_PULL"
