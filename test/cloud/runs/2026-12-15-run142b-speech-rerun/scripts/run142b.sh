#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

# Free stale prior run leftovers while keeping ~/cluaiz warm target, ~/.cluaiz, and ~/r142b/scripts intact
rm -rf "$HOME/r140" "$HOME/r141" "$HOME/r141_cpu" "$HOME/r142b/src" "$HOME/r142b/home_speech" "$HOME/r142b/results"

R="$HOME/r142b"
RES="$R/results"
SCR="$R/scripts"
SRC="$R/src"
mkdir -p "$RES" "$RES/tts_test_out" "$RES/audio8_out" "$SCR"

command -v soxi >/dev/null || (sudo DEBIAN_FRONTEND=noninteractive apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq sox libsox-fmt-all) > "$RES/apt_sox.log" 2>&1

{
  echo "DATE=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  uname -a
  grep -E '^(PRETTY_NAME|VERSION_ID|VERSION)=' /etc/os-release
  free -h
  df -h /
  nproc
  echo "cargo: $(cargo --version)"
  echo "soxi: $(soxi --version 2>&1 || true)"
} > "$RES/machine.txt" 2>&1

echo "== 1. CLONE 04c41fdf ==" | tee "$RES/pipeline.log"
git clone --recurse-submodules https://github.com/cluaiz/cluaiz.git "$SRC" > "$RES/git_clone.log" 2>&1
cd "$SRC"
git checkout 04c41fdf >> "$RES/git_clone.log" 2>&1
git submodule update --init --recursive >> "$RES/git_clone.log" 2>&1

{
  echo "HEAD=$(git rev-parse HEAD)"
  echo "SUBMODULE_LLAMA_CPP=$(git -C engine/llama/llama.cpp rev-parse HEAD)"
  git submodule status
} > "$RES/commit.txt" 2>&1
cat "$RES/commit.txt" >> "$RES/pipeline.log"

echo "== 2. CPU RELEASE BUILD ==" | tee -a "$RES/pipeline.log"
export CARGO_TARGET_DIR="$HOME/cluaiz/target"
cargo build -p cmd --release --no-default-features > "$RES/build.log" 2>&1
EC_BUILD=$?
echo "EXIT_build=$EC_BUILD" > "$RES/exit_codes.txt"
BIN="$CARGO_TARGET_DIR/release/cluaiz"
sha256sum "$BIN" > "$RES/bin_sha256.txt" 2>&1 || true
echo "BUILD_EXIT=$EC_BUILD" | tee -a "$RES/pipeline.log"

if [ "$EC_BUILD" -ne 0 ]; then
  echo "BUILD_FAILED_STOPPING" | tee -a "$RES/pipeline.log"
  exit 1
fi

echo "== 3. PULL SPEECH MODELS ==" | tee -a "$RES/pipeline.log"
export CLUAIZ_HOME="$R/home_speech"
export CLUAIZ_PORT=8011
rm -rf "$CLUAIZ_HOME" && mkdir -p "$CLUAIZ_HOME"

"$BIN" pull onnx-community/Kokoro-82M-v1.0-ONNX:uint8 2>&1 | tr '\r' '\n' > "$RES/pull_kokoro.txt"
echo "EXIT_pull_kokoro=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"

"$BIN" pull Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4 2>&1 | tr '\r' '\n' > "$RES/pull_audio8.txt"
echo "EXIT_pull_audio8=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"

"$BIN" list > "$RES/speech_list.txt" 2>&1 || true
ls -lR "$CLUAIZ_HOME/models/tts" > "$RES/tts_layout.txt" 2>&1 || true

# Resolve every folder name and file path from tts_layout.txt
python3 - "$RES/tts_layout.txt" "$RES/pull_audio8.txt" "$RES/resolved_paths.env" <<'PY'
import pathlib, re, sys

layout_text = pathlib.Path(sys.argv[1]).read_text(errors="replace")
pull_a8_text = pathlib.Path(sys.argv[2]).read_text(errors="replace")

# Parse ls -lR blocks cleanly
cur_dir = None
files = []
dirs = []
for raw_line in layout_text.splitlines():
    line = raw_line.rstrip()
    if line.endswith(":") and line.startswith("/"):
        cur_dir = pathlib.Path(line[:-1])
        dirs.append(cur_dir)
    elif cur_dir and line and not line.startswith("total ") and not line.startswith("d"):
        parts = line.split(None, 8)
        if len(parts) == 9:
            files.append(cur_dir / parts[8])

kokoro_onnx = next((str(f) for f in files if "kokoro" in str(f).lower() and f.name == "model_uint8.onnx"), "")
if not kokoro_onnx:
    kokoro_onnx = next((str(f) for f in files if "kokoro" in str(f).lower() and f.suffix == ".onnx"), "")
kokoro_dir = str(pathlib.Path(kokoro_onnx).parent) if kokoro_onnx else ""
if kokoro_dir.endswith("/onnx"):
    kokoro_dir = str(pathlib.Path(kokoro_dir).parent)

audio8_onnx = next((str(f) for f in files if "audio8" in str(f).lower() and f.name == "slow_ar_int4.onnx"), "")
if not audio8_onnx:
    audio8_onnx = next((str(f) for f in files if "audio8" in str(f).lower() and "slow_ar" in f.name and f.suffix == ".onnx"), "")
audio8_dir = str(pathlib.Path(audio8_onnx).parent) if audio8_onnx else ""

m = re.findall(r"Registered ID:\s*([^\s]+)", pull_a8_text)
audio8_id = m[-1] if m else (pathlib.Path(audio8_dir).name if audio8_dir else "")

out = [
    f"KOKORO_DIR={kokoro_dir}",
    f"KOKORO_ONNX={kokoro_onnx}",
    f"AUDIO8_DIR={audio8_dir}",
    f"AUDIO8_ONNX={audio8_onnx}",
    f"AUDIO8_ID={audio8_id}",
]
pathlib.Path(sys.argv[3]).write_text("\n".join(out) + "\n")
print("\n".join(out))
PY

source "$RES/resolved_paths.env"
cat "$RES/resolved_paths.env" >> "$RES/pipeline.log"

echo "== 4. HTTP AUDIO8 TEST ==" | tee -a "$RES/pipeline.log"
"$BIN" -vv serve > "$RES/speech_server.log" 2>&1 &
SPID=$!
for _ in $(seq 1 120); do
  curl -sf -m 2 http://127.0.0.1:8011/health >/dev/null && [ -f "$CLUAIZ_HOME/session.token" ] && break
  sleep 1
done

python3 "$SCR/r142b_http.py" 8011 "$CLUAIZ_HOME" "$AUDIO8_ID" "$RES" > "$RES/audio8_http.out" 2> "$RES/audio8_http.err"
echo "EXIT_audio8_http=$?" >> "$RES/exit_codes.txt"
kill -TERM "$SPID" 2>/dev/null || true
wait "$SPID" 2>/dev/null || true

echo "== 5. ENGINE ONNX TESTS ==" | tee -a "$RES/pipeline.log"
printf 'Hello from the Cluaiz engine.\n' > "$R/tts_sentence.txt"
cd "$SRC"

PKGS_JSON=$(python3 -c 'import json,sys; print(json.dumps([sys.argv[1], sys.argv[2]]))' "$KOKORO_ONNX" "$AUDIO8_ONNX")
CLUAIZ_HOME="$CLUAIZ_HOME" \
CLUAIZ_TTS_TEST_PACKAGES="$PKGS_JSON" \
CLUAIZ_TTS_TEST_TEXT="Hello from the Cluaiz engine." \
CLUAIZ_TTS_TEST_OUTPUT="$RES/tts_test_out" \
  cargo test --release -p onnx-engine --test media_integration -- --ignored real_installed_tts_packages_produce_nonempty_waveforms --nocapture > "$RES/test_tts_waveforms.log" 2>&1
echo "EXIT_test_tts_waveforms=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$CLUAIZ_HOME" \
CLUAIZ_AUDIO8_PACKAGE="$AUDIO8_DIR" \
CLUAIZ_TTS_TEXT_FILE="$R/tts_sentence.txt" \
CLUAIZ_TTS_OUT_DIR="$RES/audio8_out" \
  cargo test --release -p onnx-engine --lib -- --ignored test_native_audio8_pcm_chunks_recovery_and_cancellation --nocapture > "$RES/test_audio8_native.log" 2>&1
echo "EXIT_test_audio8_native=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$CLUAIZ_HOME" \
CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  cargo test --release -p onnx-engine --lib -- --ignored actual_pronunciations_fit_installed_model_symbols --nocapture > "$RES/test_kokoro_symbols.log" 2>&1
echo "EXIT_test_kokoro_symbols=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$CLUAIZ_HOME" \
CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  cargo test --release -p onnx-engine --lib -- --ignored test_long_sentence_model_token_counts --nocapture > "$RES/test_kokoro_tokens.log" 2>&1
echo "EXIT_test_kokoro_tokens=$?" >> "$RES/exit_codes.txt"

df -h / > "$RES/disk_after.txt" 2>&1
echo "RUN142B_COMPLETE" | tee -a "$RES/pipeline.log"
