#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda

OUT="$HOME/r141/results_gpu"
SRC="$HOME/r141/src"
ID3="qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M"
BASE89="$HOME/r89/base"
REL020="$HOME/r89/cz/cluaiz"
mkdir -p "$OUT" "$HOME/r141/scripts"

echo "== 1. MACHINE & GPU CHECK ==" | tee "$OUT/pipeline.log"
{
  uname -a
  cat /etc/os-release
  nvidia-smi
  free -h
  df -h /
  nproc
} > "$OUT/machine.txt" 2>&1

echo "== 2. EXTRACT ARCHIVE ded35623 & CRLF CHECK ==" | tee -a "$OUT/pipeline.log"
rm -rf "$SRC"
mkdir -p "$SRC"
sha256sum "$HOME/r141/cluaiz-ded35623.tar.gz" > "$OUT/archive_sha256.txt"
tar -xzf "$HOME/r141/cluaiz-ded35623.tar.gz" -C "$SRC"
cd "$SRC"

CRLF_FILES=$(grep -rlI $'\r' --include='*.rs' --include='*.sh' --include='*.py' --include='*.md' . || true)
{
  echo "ARCHIVE_COMMIT=$(cat "$HOME/r141/commit.txt" 2>/dev/null || echo unknown)"
  echo "CRLF_FILES_COUNT=$(printf '%s\n' "$CRLF_FILES" | sed '/^$/d' | wc -l)"
  printf '%s\n' "$CRLF_FILES"
} > "$OUT/crlf_check.txt"
if [ -n "$CRLF_FILES" ]; then
  echo "CRLF_DETECTED_STOPPING" | tee -a "$OUT/pipeline.log"
  exit 2
fi

if [ -d "$HOME/r104/src/.git/modules/engine/llama/llama.cpp" ]; then
  git clone -q --local "$HOME/r104/src/.git/modules/engine/llama/llama.cpp" "$SRC/engine/llama/llama.cpp" 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" config --bool core.bare false 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" checkout -q -f 066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5 2>/dev/null || true
fi
echo "SUBMODULE_HEAD=$(git -C engine/llama/llama.cpp rev-parse HEAD 2>&1 || true)" | tee -a "$OUT/archive_sha256.txt"

echo "== 3. DEBIAN 13 SANDBOX CHECKS (bwrap FIRST) ==" | tee -a "$OUT/pipeline.log"
if ! command -v bwrap >/dev/null 2>&1; then
  sudo apt-get update -qq > "$OUT/apt_bwrap.log" 2>&1
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq bubblewrap >> "$OUT/apt_bwrap.log" 2>&1
fi
{
  id
  bwrap --version 2>&1 || true
  cat /proc/sys/kernel/unprivileged_userns_clone 2>&1 || true
  cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>&1 || true
  bwrap --unshare-user --ro-bind / / true 2>&1
  BWRAP_EXIT=$?
  echo "BWRAP_EXIT=$BWRAP_EXIT"
} > "$OUT/bwrap_probe.txt" 2>&1
BWRAP_EXIT=$(grep -oE 'BWRAP_EXIT=[0-9]+' "$OUT/bwrap_probe.txt" | cut -d= -f2)
echo "EXIT_bwrap_probe=${BWRAP_EXIT:-1}" > "$OUT/exit_codes.txt"

export CARGO_TARGET_DIR="$HOME/r104/src/target"
if [ "${BWRAP_EXIT:-1}" -eq 0 ]; then
  cargo test -p cluaiz-agents --release > "$OUT/test_agents_deb13.log" 2>&1
  echo "EXIT_agents_deb13=$?" >> "$OUT/exit_codes.txt"
  cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$OUT/test_os_sandbox_real_deb13.log" 2>&1
  echo "EXIT_os_sandbox_real_deb13=$?" >> "$OUT/exit_codes.txt"
else
  echo "SANDBOX_BLOCKED_ON_DEBIAN13" > "$OUT/test_os_sandbox_real_deb13.log"
  echo "EXIT_agents_deb13=BLOCKED" >> "$OUT/exit_codes.txt"
  echo "EXIT_os_sandbox_real_deb13=BLOCKED" >> "$OUT/exit_codes.txt"
fi

echo "== 4. CUDA RELEASE BUILD ==" | tee -a "$OUT/pipeline.log"
cargo build -p cmd --release > "$OUT/build_gpu.log" 2>&1
BUILD_EXIT=$?
echo "BUILD_EXIT=$BUILD_EXIT" | tee -a "$OUT/build_gpu.log"
echo "EXIT_build_gpu=$BUILD_EXIT" >> "$OUT/exit_codes.txt"
BIN="$CARGO_TARGET_DIR/release/cluaiz"
sha256sum "$BIN" > "$OUT/bin_gpu_sha256.txt" 2>&1
if [ "$BUILD_EXIT" -ne 0 ]; then
  echo "GPU_BUILD_FAILED" | tee -a "$OUT/pipeline.log"
  exit "$BUILD_EXIT"
fi

echo "== 5. ONNX CUDA EP LIVE PROVISION & STRICT PASS ==" | tee -a "$OUT/pipeline.log"
rm -rf "$HOME/r141/home_onnx"
mkdir -p "$HOME/r141/home_onnx"
CLUAIZ_HOME="$HOME/r141/home_onnx" cargo test -p onnx-engine --release live_provision_and_verify_cuda_ep -- --ignored --nocapture > "$OUT/test_onnx_cuda_ep.log" 2>&1
echo "EXIT_onnx_cuda_ep=$?" >> "$OUT/exit_codes.txt"
ls -la "$HOME/r141/home_onnx/bin/" > "$OUT/onnx_home_bin_layout.txt" 2>&1 || true
rm -rf "$HOME/r141/home_onnx"

echo "== 6. SPEED A/B (Run 107 Section 5, sequential) ==" | tee -a "$OUT/pipeline.log"
{
  "$REL020" --version 2>&1 || true
  sha256sum "$REL020"
  "$BIN" --version 2>&1 || true
  sha256sum "$BIN"
} > "$OUT/ab_binaries_sha256.txt"

command -v /usr/bin/time >/dev/null || sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq time >/dev/null 2>&1
PROMPTS="$SRC/cmd/src/cli/data/bench_mtp_prompts.json"
HOG="$SRC/test/cloud/remote/vram_hog.py"

mkdir -p "$OUT/ab"
python3 "$HOG" 0 8 30000 > "$OUT/ab/hog.log" 2>&1 &
HOGPID=$!
sleep 20
cat "$OUT/ab/hog.log" >> "$OUT/pipeline.log"

run_one_ab() {
  local label="$1" bin="$2"
  for r in 1 2 3; do
    local tag="${label}_r${r}"
    local H="$HOME/r141/home_${tag}"
    rm -rf "$H"
    mkdir -p "$H"
    (cd "$BASE89" && tar --exclude=./models -cf - .) | tar -xf - -C "$H"
    ln -s "$BASE89/models" "$H/models"

    # Sequential bench (long tg400 + pp512)
    sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
    sudo systemd-run --scope --quiet --unit="r141-b-${tag}" -p MemoryMax=12288M -p MemorySwapMax=0 \
      sudo -u "$USER" env -i HOME="$HOME" PATH="$PATH" USER="$USER" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 \
      CLUAIZ_NONINTERACTIVE=1 CLUAIZ_MTP=off CLUAIZ_HOME="$H" \
      /usr/bin/time -v -o "$OUT/ab/${tag}_bench.time" \
      "$bin" bench "$ID3" --flash-attn auto -t 4 -p 512 -n 128,400 -r 1 -vv > "$OUT/ab/${tag}_bench.md" 2> "$OUT/ab/${tag}_bench.log"

    # Sequential serve (long tg + serve pp512) on fresh home copy
    local Hs="$HOME/r141/home_${tag}_srv"
    rm -rf "$Hs"
    mkdir -p "$Hs"
    (cd "$BASE89" && tar --exclude=./models -cf - .) | tar -xf - -C "$Hs"
    ln -s "$BASE89/models" "$Hs/models"

    sync; echo 3 | sudo tee /proc/sys/vm/drop_caches >/dev/null
    sudo systemd-run --scope --quiet --unit="r141-s-${tag}" -p MemoryMax=12288M -p MemorySwapMax=0 \
      sudo -u "$USER" env -i HOME="$HOME" PATH="$PATH" USER="$USER" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 \
      CLUAIZ_NONINTERACTIVE=1 CLUAIZ_MTP=off CLUAIZ_HOME="$Hs" \
      /usr/bin/time -v -o "$OUT/ab/${tag}_serve.time" \
      "$bin" -vv serve > "$OUT/ab/${tag}_serve.log" 2>&1 &
    local spid=$!
    for _ in $(seq 1 300); do
      curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break
      sleep 1
    done
    python3 "$HOME/r141/scripts/r141_ab_speed.py" 8011 "$Hs" "$ID3" "$PROMPTS" "$OUT/ab/${tag}_serve.jsonl" > "$OUT/ab/${tag}_client.out" 2> "$OUT/ab/${tag}_client.err"
    echo "EXIT_ab_${tag}_serve=$?" >> "$OUT/exit_codes.txt"
    pkill -TERM -f "cluaiz -vv serve" || true
    wait "$spid" 2>/dev/null || true
    rm -rf "$H" "$Hs"
  done
}

run_one_ab "rel020" "$REL020"
run_one_ab "bded35623" "$BIN"
kill "$HOGPID" 2>/dev/null || true
wait "$HOGPID" 2>/dev/null || true

echo "== 7. SPEECH ONNX (Kokoro via catalogue + audio8 check) ==" | tee -a "$OUT/pipeline.log"
HOME_SP="$HOME/r141/home_speech"
rm -rf "$HOME_SP"
mkdir -p "$HOME_SP" "$OUT/tts_out"
{
  curl -sS -H "X-Cluaiz-Client: native-cli" "https://cluaiz.com/api/models/resolve?id=kokoro-82m-onnx" || true
  echo ""
  CLUAIZ_HOME="$HOME_SP" CLUAIZ_NONINTERACTIVE=1 "$BIN" pull kokoro-82m-onnx || CLUAIZ_HOME="$HOME_SP" CLUAIZ_NONINTERACTIVE=1 "$BIN" pull kokoro-82m || CLUAIZ_HOME="$HOME_SP" CLUAIZ_NONINTERACTIVE=1 "$BIN" pull kokoro || true
  curl -sS -H "X-Cluaiz-Client: native-cli" "https://cluaiz.com/api/models/resolve?id=audio8" || true
  echo ""
  CLUAIZ_HOME="$HOME_SP" CLUAIZ_NONINTERACTIVE=1 "$BIN" pull audio8 || true
  find "$HOME_SP/models" -maxdepth 4 2>&1 || true
} > "$OUT/speech_setup.log" 2>&1

KOKORO_DIR=$(find "$HOME_SP/models" -mindepth 2 -maxdepth 3 -type d -iname '*kokoro*' | head -n1 || true)
KOKORO_ONNX=$(find "$KOKORO_DIR" -maxdepth 3 -name '*.onnx' 2>/dev/null | head -n1 || true)
echo "KOKORO_DIR=${KOKORO_DIR:-MISSING}" >> "$OUT/speech_setup.log"
echo "KOKORO_ONNX=${KOKORO_ONNX:-MISSING}" >> "$OUT/speech_setup.log"

if [ -n "${KOKORO_DIR:-}" ] && [ -n "${KOKORO_ONNX:-}" ]; then
  PKGS_JSON=$(python3 -c 'import json,sys; print(json.dumps([sys.argv[1]]))' "$KOKORO_ONNX")
  CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  CLUAIZ_TTS_TEST_PACKAGES="$PKGS_JSON" \
  CLUAIZ_TTS_TEST_TEXT="Hello from Cluaiz speech verification on NVIDIA L4." \
  CLUAIZ_TTS_TEST_OUTPUT="$OUT/tts_out" \
    cargo test -p onnx-engine --release actual_pronunciations_fit_installed_model_symbols -- --ignored --nocapture > "$OUT/speech_g2p.log" 2>&1
  echo "EXIT_speech_g2p=$?" >> "$OUT/exit_codes.txt"

  CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
    cargo test -p onnx-engine --release test_long_sentence_model_token_counts -- --ignored --nocapture > "$OUT/speech_chunk.log" 2>&1
  echo "EXIT_speech_chunk=$?" >> "$OUT/exit_codes.txt"

  CLUAIZ_TTS_TEST_MODEL="$KOKORO_DIR" \
  CLUAIZ_TTS_TEST_PACKAGES="$PKGS_JSON" \
  CLUAIZ_TTS_TEST_TEXT="Hello from Cluaiz speech verification on NVIDIA L4." \
  CLUAIZ_TTS_TEST_OUTPUT="$OUT/tts_out" \
    cargo test -p onnx-engine --release --test media_integration real_installed_tts_packages_produce_nonempty_waveforms -- --ignored --nocapture > "$OUT/speech_tts_wav.log" 2>&1
  echo "EXIT_speech_tts_wav=$?" >> "$OUT/exit_codes.txt"
else
  echo "EXIT_speech_kokoro=BLOCKED_MISSING_KOKORO" >> "$OUT/exit_codes.txt"
fi
echo "EXIT_speech_audio8=BLOCKED_NO_AUDIO8_PACKAGE" >> "$OUT/exit_codes.txt"
rm -rf "$HOME_SP"

echo "== 8. GPU TWO CONCURRENT CHATS + CONTEXT OVERLAP ==" | tee -a "$OUT/pipeline.log"
HOME_GOV="$HOME/r141/home_gpu_overlap"
rm -rf "$HOME_GOV"
mkdir -p "$HOME_GOV/models/chat"
ln -s "$BASE89/models/chat/phi-4-mini-instruct-gguf-Q4_K_M" "$HOME_GOV/models/chat/phi-4-mini-instruct-gguf-Q4_K_M"
GPU_MODEL_ID="phi-4-mini-instruct-gguf-Q4_K_M"
echo "GPU_OVERLAP_MODEL_ID=$GPU_MODEL_ID" > "$OUT/gpu_overlap_meta.txt"

CLUAIZ_HOME="$HOME_GOV" CLUAIZ_PORT=8011 "$BIN" -vv serve > "$OUT/gpu_overlap_server.log" 2>&1 &
GPID=$!
for _ in $(seq 1 60); do
  curl -sf -m 2 http://127.0.0.1:8011/health > /dev/null && [ -f "$HOME_GOV/session.token" ] && break
  sleep 0.5
done
nvidia-smi --query-gpu=memory.used,memory.total,utilization.gpu --format=csv,noheader > "$OUT/gpu_overlap_vram_before.txt" 2>&1
CLUAIZ_HOME="$HOME_GOV" python3 -B "$SRC/test/cep/context_overlap.py" "$GPU_MODEL_ID" > "$OUT/gpu_context_overlap.json" 2> "$OUT/gpu_context_overlap.err"
echo "EXIT_gpu_context_overlap=$?" >> "$OUT/exit_codes.txt"
nvidia-smi --query-gpu=memory.used,memory.total,utilization.gpu --format=csv,noheader > "$OUT/gpu_overlap_vram_after.txt" 2>&1
kill -TERM "$GPID" 2>/dev/null || true
wait "$GPID" 2>/dev/null || true

df -h / > "$OUT/disk_after.txt" 2>&1
echo "CLUAIZ_32GB_RUN141_COMPLETE" | tee -a "$OUT/pipeline.log"
