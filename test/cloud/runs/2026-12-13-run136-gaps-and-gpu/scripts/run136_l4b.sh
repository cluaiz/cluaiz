#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
export PATH="/usr/local/cuda/bin:$PATH"
OUT="$HOME/r136/out_l4"
mkdir -p "$OUT" "$HOME/r136/home_pull"

echo "== SUBMODULE_UPDATE $(date -u +%T)"
cd "$HOME/cluaiz"
git submodule update --init --recursive > "$OUT/submodule.log" 2>&1
echo "SUBMODULE_EXIT=$?" >> "$OUT/submodule.log"

echo "== BUILD_CUDA $(date -u +%T)"
cargo build -p cmd --release > "$OUT/build_l4.log" 2>&1
B_EXIT=$?
echo "BUILD_EXIT=$B_EXIT" | tee -a "$OUT/build_l4.log"
BIN="$HOME/cluaiz/target/release/cluaiz"
if [ -f "$BIN" ]; then
  sha256sum "$BIN" > "$OUT/binary_sha256_l4.txt"
fi

echo "== PULL_MTP_AND_GRANITE $(date -u +%T)"
export CLUAIZ_HOME="$HOME/r136/home_pull"
"$BIN" pull qwen3.5-2b-mtp-gguf-Q4_K_M > "$OUT/pull_mtp.log" 2>&1 || true
echo "EXIT_pull_mtp=$?" >> "$OUT/pull_mtp.log"
"$BIN" pull granite31-3b-a800m-iq4xs > "$OUT/pull_granite.log" 2>&1 || true
echo "EXIT_pull_granite=$?" >> "$OUT/pull_granite.log"

MTP_GGUF=$(find "$HOME/r136/home_pull/models" -iname '*.gguf' | head -n 1 || true)
echo "MTP_GGUF=$MTP_GGUF" > "$OUT/mtp_model_path.txt"
if [ -n "$MTP_GGUF" ]; then
  echo "== RUN_MTP_IGNORED $(date -u +%T)"
  rm -rf "$HOME/r136/home_mtp"
  mkdir -p "$HOME/r136/home_mtp"
  export CLUAIZ_HOME="$HOME/r136/home_mtp"
  export CLUAIZ_MTP_TEST_HOME="$HOME/r136/home_mtp"
  export CLUAIZ_MTP_TEST_MODEL="$MTP_GGUF"
  cargo test --release -p cluaiz-api --test mtp_contract -- --ignored --nocapture > "$OUT/test_mtp_ignored.log" 2>&1
  echo "EXIT_mtp_ignored=$?" >> "$OUT/test_mtp_ignored.log"
fi
echo "== L4B_DONE $(date -u +%T)"
