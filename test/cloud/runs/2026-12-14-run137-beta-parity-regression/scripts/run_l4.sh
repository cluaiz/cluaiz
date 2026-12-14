#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda
BIN=~/r104/src/target/release/cluaiz
OUT=~/r137/results_l4
MODELS=~/r118/home/models

mkdir -p "$OUT" ~/r137/home_status

# 1. Check Engine status & Granite catalog search
CLUAIZ_HOME=~/r137/home_status "$BIN" status > "$OUT/cluaiz_status.txt" 2>&1 || true
CLUAIZ_HOME=~/r137/home_status "$BIN" list > "$OUT/granite_catalog.txt" 2>&1 || true
echo "--- grep granite ---" >> "$OUT/granite_catalog.txt"
grep -i granite "$OUT/granite_catalog.txt" >> "$OUT/granite_catalog.txt" 2>&1 || echo "NO_GRANITE_MATCH_IN_CLUAIZ_LIST" >> "$OUT/granite_catalog.txt"

# 2. Phase 3 L4 GPU suite (small + medium + MoE + switch + controls + context_report + concurrency + cancel)
python3 -u ~/r137/scripts/phase3_l4.py "$BIN" "$OUT" "$MODELS" > "$OUT/phase3_l4_run.log" 2>&1
echo "EXIT_PHASE3=$?" >> "$OUT/exit_codes.txt"

# 3. cluaiz-runtime release tests on L4 machine
cd ~/r104/src
/usr/bin/time -v cargo test --release -p cluaiz-runtime --no-fail-fast > "$OUT/test_cluaiz_runtime.log" 2>&1
echo "EXIT_CLUAIZ_RUNTIME=$?" >> "$OUT/exit_codes.txt"

# 4. Check onnx-engine CUDA EP driver ignored tests if enough disk (> 3GB)
AVAIL_KB=$(df -k --output=avail / | tail -n1 | tr -d ' ')
echo "AVAIL_KB=$AVAIL_KB" >> "$OUT/exit_codes.txt"
if [ "$AVAIL_KB" -gt 3000000 ]; then
  CLUAIZ_HOME=~/r137/home_onnx cargo test --release -p onnx-engine -- --ignored --nocapture > "$OUT/test_onnx_ignored.log" 2>&1
  echo "EXIT_ONNX_IGNORED=$?" >> "$OUT/exit_codes.txt"
else
  echo "SKIPPED_ONNX_LOW_DISK" > "$OUT/test_onnx_ignored.log"
fi

echo "RUN_L4_COMPLETE"
df -h > "$OUT/disk_after.txt"
