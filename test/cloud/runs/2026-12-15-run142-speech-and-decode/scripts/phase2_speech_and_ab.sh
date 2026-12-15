#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:/usr/local/cuda/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r142"
RES="$R/results"
SRC="$R/src"
BIN="$SRC/target/release/cluaiz"
BASE89="$HOME/ch"
ID3="qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M"
MODEL_GGUF="$BASE89/models/chat/$ID3/Qwen3-30B-A3B-Instruct-2507-Q4_K_M.gguf"
PROMPTS="$SRC/cmd/src/cli/data/bench_mtp_prompts.json"
HOG="$SRC/test/cloud/remote/vram_hog.py"
HOME_SP="$R/home_speech"

# Ensure no stray server on 8011
sudo pkill -TERM -x cluaiz 2>/dev/null || true
sudo pkill -TERM -x llama-server 2>/dev/null || true
sleep 2

echo "== 6. PART A2 HTTP /v1/audio/speech ==" | tee -a "$RES/pipeline.log"
KID=$(grep -ao 'Registered ID: *[^ ]*' "$RES/pull_kokoro.txt" | awk '{print $NF}' | tail -n1)
AID=$(grep -ao 'Registered ID: *[^ ]*' "$RES/pull_audio8.txt" | awk '{print $NF}' | tail -n1)
echo "KID=$KID AID=$AID" | tee -a "$RES/pipeline.log"

CLUAIZ_HOME="$HOME_SP" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 \
  "$BIN" -vv serve > "$RES/speech_server.log" 2>&1 &
SPID=$!
for _ in $(seq 1 120); do
  curl -sf -m 2 http://127.0.0.1:8011/health >/dev/null && [ -f "$HOME_SP/session.token" ] && break
  sleep 1
done

python3 "$R/scripts/r142_speech_http.py" 8011 "$HOME_SP" "$KID" "$AID" "$RES" > "$RES/speech_http.out" 2> "$RES/speech_http.err"
echo "EXIT_speech_http=$?" >> "$RES/exit_codes.txt"
kill -TERM "$SPID" 2>/dev/null || true
wait "$SPID" 2>/dev/null || true

echo "== 7. PART A3 ONNX ENGINE TESTS ==" | tee -a "$RES/pipeline.log"
KOKORO_DIR="$HOME_SP/models/tts/onnx-community-kokoro-82m-v1.0-onnx-UINT8"
KOKORO_ONNX="$KOKORO_DIR/onnx/model_uint8.onnx"
AUDIO8_DIR="$HOME_SP/models/tts/edge0-ai-audio8-tts"
AUDIO8_ONNX="$AUDIO8_DIR/slow_ar_fp16.onnx"
PKGS_JSON=$(python3 -c 'import json,sys; print(json.dumps([sys.argv[1], sys.argv[2]]))' "$KOKORO_ONNX" "$AUDIO8_ONNX")
printf 'Hello from the Cluaiz engine.\n' > "$R/tts_sentence.txt"

cd "$SRC"
CLUAIZ_HOME="$HOME_SP" \
CLUAIZ_TTS_TEST_PACKAGES="$PKGS_JSON" \
CLUAIZ_TTS_TEST_TEXT="Hello from the Cluaiz engine." \
CLUAIZ_TTS_TEST_OUTPUT="$RES/tts_test_out" \
  cargo test --release -p onnx-engine --test media_integration -- --ignored real_installed_tts_packages_produce_nonempty_waveforms --nocapture > "$RES/test_tts_waveforms.log" 2>&1
echo "EXIT_test_tts_waveforms=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$HOME_SP" \
CLUAIZ_AUDIO8_PACKAGE="$AUDIO8_DIR" \
CLUAIZ_TTS_TEXT_FILE="$R/tts_sentence.txt" \
CLUAIZ_TTS_OUT_DIR="$RES/audio8_out" \
  cargo test --release -p onnx-engine --lib -- --ignored test_native_audio8_pcm_chunks_recovery_and_cancellation --nocapture > "$RES/test_audio8_native.log" 2>&1
echo "EXIT_test_audio8_native=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$HOME_SP" \
CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  cargo test --release -p onnx-engine --lib -- --ignored actual_pronunciations_fit_installed_model_symbols --nocapture > "$RES/test_kokoro_symbols.log" 2>&1
echo "EXIT_test_kokoro_symbols=$?" >> "$RES/exit_codes.txt"

CLUAIZ_HOME="$HOME_SP" \
CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  cargo test --release -p onnx-engine --lib -- --ignored test_long_sentence_model_token_counts --nocapture > "$RES/test_kokoro_tokens.log" 2>&1
echo "EXIT_test_kokoro_tokens=$?" >> "$RES/exit_codes.txt"

echo "== 8. PART B SPEED A/B (4x3 SEQUENTIAL ROUNDS) ==" | tee -a "$RES/pipeline.log"
REL020="$HOME/r89/cz/cluaiz"
LLAMA_OLD="$R/llama_a2d0fbed/build/bin/llama-server"
LLAMA_NEW="$R/llama_066fed9d/build/bin/llama-server"
LLAMA_FLAGS="-m $MODEL_GGUF -ngl -1 --n-cpu-moe 48 --moe-cache-mib 4545 --moe-cache-cpu-share 0.8 -c 16384 -b 512 -ub 512 -t 4 -tb 4 -fa auto -np 1 --host 127.0.0.1 --port 8011"
echo "$LLAMA_FLAGS" > "$RES/llama_server_flags.txt"

{
  sha256sum "$REL020" "$BIN" "$LLAMA_OLD" "$LLAMA_NEW"
} > "$RES/ab_binaries_sha256.txt" 2>&1

pkill -f vram_hog.py 2>/dev/null || true
sleep 2
python3 "$HOG" 0 8 30000 > "$RES/ab/hog.log" 2>&1 &
HOGPID=$!
sleep 20
cat "$RES/ab/hog.log" >> "$RES/pipeline.log"

wait_port_free() {
  for _ in $(seq 1 30); do
    curl -sf -m 1 http://127.0.0.1:8011/health >/dev/null 2>&1 || return 0
    sleep 1
  done
}

run_engine_ab() {
  local label="$1" bin="$2"
  for r in 1 2 3; do
    local tag="${label}_r${r}"
    local H="$R/home_${tag}"
    rm -rf "$H" && mkdir -p "$H"
    (cd "$BASE89" && tar --exclude=./models -cf - .) | tar -xf - -C "$H"
    ln -s "$BASE89/models" "$H/models"

    wait_port_free
    sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
    sudo systemd-run --scope --quiet --unit="r142-${tag}" -p MemoryMax=12288M -p MemorySwapMax=0 \
      sudo -u "$USER" env -i HOME="$HOME" PATH="$PATH" USER="$USER" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 \
      CLUAIZ_NONINTERACTIVE=1 CLUAIZ_MTP=off CLUAIZ_HOME="$H" \
      /usr/bin/time -v -o "$RES/ab/${tag}_serve.time" \
      "$bin" -vv serve > "$RES/ab/${tag}_serve.log" 2>&1 &
    local spid=$!
    for _ in $(seq 1 300); do
      curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && [ -f "$H/session.token" ] && break
      sleep 1
    done
    python3 "$R/scripts/r142_speed_client.py" engine 8011 "$H" "$ID3" "$PROMPTS" "$RES/ab/${tag}_serve.jsonl" > "$RES/ab/${tag}_client.out" 2> "$RES/ab/${tag}_client.err"
    echo "EXIT_ab_${tag}=$?" >> "$RES/exit_codes.txt"
    sudo pkill -TERM -x cluaiz 2>/dev/null || true
    wait "$spid" 2>/dev/null || true
    rm -rf "$H"
  done
}

run_llama_ab() {
  local label="$1" bin="$2"
  for r in 1 2 3; do
    local tag="${label}_r${r}"
    wait_port_free
    sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
    sudo systemd-run --scope --quiet --unit="r142-${tag}" -p MemoryMax=12288M -p MemorySwapMax=0 \
      sudo -u "$USER" env -i HOME="$HOME" PATH="$PATH" USER="$USER" \
      /usr/bin/time -v -o "$RES/ab/${tag}_serve.time" \
      "$bin" $LLAMA_FLAGS > "$RES/ab/${tag}_serve.log" 2>&1 &
    local spid=$!
    for _ in $(seq 1 300); do
      curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break
      sleep 1
    done
    python3 "$R/scripts/r142_speed_client.py" llama 8011 "-" "$ID3" "$PROMPTS" "$RES/ab/${tag}_serve.jsonl" > "$RES/ab/${tag}_client.out" 2> "$RES/ab/${tag}_client.err"
    echo "EXIT_ab_${tag}=$?" >> "$RES/exit_codes.txt"
    sudo pkill -TERM -x llama-server 2>/dev/null || true
    wait "$spid" 2>/dev/null || true
  done
}

run_engine_ab "eng020" "$REL020"
run_engine_ab "eng61929a2b" "$BIN"
run_llama_ab "llama_a2d0fbed" "$LLAMA_OLD"
run_llama_ab "llama_066fed9d" "$LLAMA_NEW"

kill "$HOGPID" 2>/dev/null || true
wait "$HOGPID" 2>/dev/null || true

df -h / > "$RES/disk_after_phase2.txt" 2>&1
echo "PHASE2_RUN142_COMPLETE" | tee -a "$RES/pipeline.log"
