#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda

OUT="$HOME/r139/results_l4"
SRC="$HOME/r139/src"
mkdir -p "$OUT" "$HOME/r139"

echo "== 1. MACHINE INFO =="
{
  uname -a
  cat /etc/os-release
  nvidia-smi
  free -h
  df -h /
  nproc
} > "$OUT/machine.txt" 2>&1

echo "== 2. CLEAN CHECKOUT ac347dea & PATCH =="
rm -rf "$SRC"
git clone -q --local "$HOME/cluaiz" "$SRC"
cd "$SRC"
git fetch -q "$HOME/r139/inc139.bundle" HEAD:refs/heads/r139-bundle
git checkout -q -f ac347dea116723b502425d5510fd0ec3ae78a5ef
if [ -d "$HOME/cluaiz/.git/modules/engine/llama/llama.cpp" ]; then
  git clone -q --local "$HOME/cluaiz/.git/modules/engine/llama/llama.cpp" "$SRC/engine/llama/llama.cpp" 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" config --bool core.bare false 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" checkout -q -f "$(git -C "$SRC" ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')" 2>/dev/null || true
else
  git submodule update --init --recursive engine/llama/llama.cpp 2>&1 || true
fi

{
  echo "BASE_HEAD=$(git rev-parse HEAD)"
  echo "SUBMODULE_HEAD=$(git -C engine/llama/llama.cpp rev-parse HEAD 2>&1 || true)"
  sha256sum "$HOME/r139/2026-12-14-run137-recheck.patch"
  git apply --check "$HOME/r139/2026-12-14-run137-recheck.patch"
  echo "APPLY_CHECK_EXIT=$?"
} > "$OUT/patch_verify.txt" 2>&1

git apply "$HOME/r139/2026-12-14-run137-recheck.patch" >> "$OUT/patch_verify.txt" 2>&1
echo "GIT_APPLY_EXIT=$?" >> "$OUT/patch_verify.txt"
git status --short >> "$OUT/patch_verify.txt"
git diff --stat >> "$OUT/patch_verify.txt"

echo "== 3. CUDA RELEASE BUILD =="
export CARGO_TARGET_DIR="$HOME/cluaiz/target"
cargo build -p cmd --release > "$OUT/build.log" 2>&1
BUILD_EXIT=$?
echo "BUILD_EXIT=$BUILD_EXIT" | tee -a "$OUT/build.log"
BIN="$CARGO_TARGET_DIR/release/cluaiz"
sha256sum "$BIN" > "$OUT/bin_sha256.txt" 2>&1

echo "== 4. ONNX PROVIDER LAYOUT & STRICT CUDA EP TEST =="
cargo test -p onnx-engine --release -- nested_cuda_test_uses_one_complete_provider_pair --nocapture > "$OUT/test_onnx_nested_unit.log" 2>&1
echo "EXIT_onnx_nested=$?" > "$OUT/exit_codes.txt"

{
  echo "=== PROFILE DIR ($CARGO_TARGET_DIR/release) ==="
  ls -la "$CARGO_TARGET_DIR/release/"libonnxruntime_providers_* 2>&1 || true
  echo "=== DEPS DIR ($CARGO_TARGET_DIR/release/deps) ==="
  ls -la "$CARGO_TARGET_DIR/release/deps/"libonnxruntime_providers_* 2>&1 || true
  echo "=== TEST BINARY DIRS (BEFORE live test) ==="
  ls -la "$CARGO_TARGET_DIR/release/build/onnx-engine/"*/out/ 2>&1 || true
} > "$OUT/provider_layout.txt"

rm -rf "$HOME/r139/home_onnx"
mkdir -p "$HOME/r139/home_onnx"
CLUAIZ_HOME="$HOME/r139/home_onnx" cargo test -p onnx-engine --release -- live_provision_and_verify_cuda_ep --ignored --nocapture > "$OUT/test_onnx_cuda_ep.log" 2>&1
echo "EXIT_onnx_cuda_ep=$?" >> "$OUT/exit_codes.txt"

{
  echo "=== TEST BINARY DIRS (AFTER live test) ==="
  ls -la "$CARGO_TARGET_DIR/release/build/onnx-engine/"*/out/ 2>&1 || true
  echo "=== HOME_ONNX BIN DIR ==="
  ls -la "$HOME/r139/home_onnx/bin/" 2>&1 || true
} >> "$OUT/provider_layout.txt"

rm -rf "$HOME/r139/home_onnx"

echo "== 5. SPEECH FIXTURE CHECK =="
{
  echo "CLUAIZ_AUDIO8_PACKAGE=${CLUAIZ_AUDIO8_PACKAGE:-UNSET}"
  echo "CLUAIZ_TTS_TEST_MODEL=${CLUAIZ_TTS_TEST_MODEL:-UNSET}"
  echo "CLUAIZ_TTS_TEST_PACKAGES=${CLUAIZ_TTS_TEST_PACKAGES:-UNSET}"
  find "$HOME/ch-run21/models" -maxdepth 3 2>&1 || true
} > "$OUT/speech_fixtures_check.txt"

echo "== 6. STAGE L4 MODELS & RUN RECHECK =="
HOME_L4="$HOME/r139/home_l4"
rm -rf "$HOME_L4"
mkdir -p "$HOME_L4/models/chat"
ln -s "$HOME/ch-run21/models/chat/llama-3.2-3b-instruct-gguf-Q4_K_M" "$HOME_L4/models/chat/llama-3.2-3b-instruct-gguf-Q4_K_M"
if [ "$BUILD_EXIT" -ne 0 ]; then
  echo "EXIT_model_pull=SKIPPED_BUILD_FAILED" >> "$OUT/exit_codes.txt"
  echo "EXIT_l4_recheck=SKIPPED_BUILD_FAILED" >> "$OUT/exit_codes.txt"
else
  {
    CLUAIZ_HOME="$HOME_L4" "$BIN" list || true
    CLUAIZ_HOME="$HOME_L4" "$BIN" pull qwen3-1.7b-iq4xs || CLUAIZ_HOME="$HOME_L4" "$BIN" pull Qwen/Qwen3-1.7B-GGUF:Q8_0
    ls -la "$HOME_L4/models/chat"
  } > "$OUT/model_pull.log" 2>&1
  echo "EXIT_model_pull=$?" >> "$OUT/exit_codes.txt"

  python3 -u "$HOME/r139/scripts/l4_recheck.py" "$BIN" "$OUT" "$HOME_L4" > "$OUT/l4_recheck_run.log" 2>&1
  echo "EXIT_l4_recheck=$?" >> "$OUT/exit_codes.txt"
fi

df -h / > "$OUT/disk_after.txt"
echo "L4_RUN139_COMPLETE"
