#!/usr/bin/env bash
# Run 105 on a VM: chat load baseline (plan P0) and the admission queue. Isolated home ~/homes, port 8011.
# Steps: pull | baseline <model id> <tag> | admission <model id>
set -x
OUT=~/out; mkdir -p $OUT
S=~/cluaiz/test/cloud/runs/2026-12-05-run105-baseline/scripts
export CLUAIZ_BIN=${CLUAIZ_BIN:-~/cluaiz/target/release/cluaiz} RUN_HOMES=~/homes CLUAIZ_NONINTERACTIVE=1 CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1
case "$1" in
  pull)
    export CLUAIZ_HOME=~/homes/models; mkdir -p $CLUAIZ_HOME
    for m in unsloth/Qwen3-0.6B-GGUF:Q4_K_M unsloth/Qwen3-4B-GGUF:Q4_K_M; do $CLUAIZ_BIN pull $m < /dev/null >> $OUT/pull_chat.out 2>&1; done
    $CLUAIZ_BIN list >> $OUT/pull_chat.out 2>&1 ;;
  baseline)
    export CLUAIZ_HOME=~/homes/models
    $CLUAIZ_BIN serve > $OUT/server_baseline_$3.log 2>&1 & PID=$!
    for i in $(seq 120); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
    python3 $S/baseline_load.py "$2" ${LEVELS:-1,4} ${ROUNDS:-5} > $OUT/baseline_$3.out 2>&1
    nvidia-smi --query-gpu=memory.used --format=csv >> $OUT/baseline_$3.out 2>/dev/null
    kill $PID; sleep 3; kill -9 $PID 2>/dev/null ;;
  admission)
    cd $S && python3 admission_e2e.py "$2" > $OUT/admission.out 2>&1 ;;
esac
echo "STEP_DONE $1"
