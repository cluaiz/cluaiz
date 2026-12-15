#!/usr/bin/env bash
# Run 119 on the L4 VM cluaiz-32gb: recheck of the model-switch fix at commit 7d9381f1 (branch feat/key-security).
# Reuses ~/r104/src (incremental `cargo build -p cmd --release`) and ~/r118/home (port 8011, ulimit -n 1024).
# Steps: build | switch <slots> <n> | ladder_smoke
set -uo pipefail
R=~/r119; OUT=$R/out; S=$R/scripts; H=~/r118/home; SRC=~/r104/src; BIN=$SRC/target/release/cluaiz
mkdir -p $OUT
Q3=qwen3-0.6b-gguf-Q4_K_M; Q4=qwen4-35b-a3b-gguf-UD-IQ2_XXS
source ~/.cargo/env 2>/dev/null
settings() {  # <slots> <ctx_per_slot> <max_queued> [embeddings enabled]
  echo "{\"optimization\":{\"n_gpu_layers\":-1},\"embeddings\":{\"enabled\":${4:-false}},\"serving\":{\"slots\":$1,\"ctx_per_slot\":$2,\"max_queued\":$3,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}" > $H/config/settings.json
}
serve() {  # <log tag> [extra env]
  env ${2:-} CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_$1.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
  echo "open-file limit of the Engine ($1): $(grep 'Max open files' /proc/$PID/limits)" >> $OUT/limits.txt
}
stop() { kill $PID; sleep 4; kill -9 $PID 2>/dev/null; wait $PID 2>/dev/null; sleep 2; }
echo "ulimit -n in this shell: $(ulimit -n)" >> $OUT/limits.txt
case "$1" in
  build)
    cd $SRC && git rev-parse HEAD > $OUT/commit.txt
    (uname -a; nproc; free -m; nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv,noheader) > $OUT/machine.txt
    cd $SRC && /usr/bin/time -v cargo build -p cmd --release > $OUT/build.log 2>&1
    rc=$?; echo "exit $rc" >> $OUT/build.log
    tail -3 $OUT/build.log; grep -E "Elapsed|Maximum resident" $OUT/build.log
    [ $rc -eq 0 ] || exit $rc ;;
  switch)  # <slots> <n>
    SL=$2; N=$3; TAG="switch_s${SL}"
    settings $SL 2048 64; serve $TAG
    cp $H/config/model_registry.json $OUT/registry_before_${TAG}.json
    python3 $S/check119.py switch $H $Q3 $Q4 $N > $OUT/${TAG}.out 2>&1
    rc=$?
    cp $H/config/model_registry.json $OUT/registry_after_${TAG}.json
    echo "server log: $(grep -c 'general.architecture' $OUT/server_${TAG}.log) general.architecture lines, $(grep -c 'could not be read' $OUT/server_${TAG}.log) 'could not be read' lines, $(grep -c 'No model loaded in EngineHost' $OUT/server_${TAG}.log) 'No model loaded in EngineHost' lines" >> $OUT/${TAG}.out
    stop; tail -3 $OUT/${TAG}.out
    echo "check119 exit $rc" ;;
  ladder_smoke)  # qwen3-0.6b, slots 8, users 1 and 8, 2 rounds, max_tokens 128
    settings 8 2048 1000; serve ladder_q3_s8
    python3 $S/multi_load.py $Q3 1,8 2 128 > $OUT/ladder_q3_s8.out 2>&1
    echo "server log: $(grep -c '\[Batch\]' $OUT/server_ladder_q3_s8.log) [Batch] lines" >> $OUT/ladder_q3_s8.out
    stop; grep level $OUT/ladder_q3_s8.out; tail -1 $OUT/ladder_q3_s8.out ;;
esac
echo "STEP_DONE $1 ${2:-} $(date -u +%T)"
