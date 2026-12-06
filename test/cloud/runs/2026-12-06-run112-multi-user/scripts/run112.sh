#!/usr/bin/env bash
# Run 112 on a VM: shared steps (serving.slots) under load. Isolated homes under ~/r112/homes, port 8011.
# Steps: build [cpu|gpu] | pull | ladder <tag> <slots> <ctx_per_slot> <levels> | edge <slots> | soak <slots> <users> <minutes>
# | buildbase (the branch's base commit, kept in ~/r112/base) | pull2 | speed <rounds>
# | golden (run 109's 14 golden cases at one slot: base twice, new twice; models in ~/r112/golden_home)
set -uo pipefail
R=~/r112; SRC=$R/src; OUT=$R/out; mkdir -p $OUT
S=$SRC/test/cloud/runs/2026-12-06-run112-multi-user/scripts
source ~/.cargo/env 2>/dev/null
BIN=$SRC/target/release/cluaiz
MODEL=qwen3-0.6b-gguf-Q4_K_M
HOME_M=$R/homes/models
settings() {  # <slots> <ctx_per_slot> <max_queued> <gpu layers>
  mkdir -p $HOME_M/config
  echo "{\"optimization\":{\"n_gpu_layers\":$4},\"embeddings\":{\"enabled\":false},\"serving\":{\"slots\":$1,\"ctx_per_slot\":$2,\"max_queued\":$3,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}" > $HOME_M/config/settings.json
}
serve() {
  CLUAIZ_HOME=$HOME_M CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_$1.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
}
stop() { kill $PID; sleep 3; kill -9 $PID 2>/dev/null; }
GPU=${GPU:-0}
case "$1" in
  build)
    mkdir -p $R && cd $R
    [ -d $SRC ] || git clone -q https://github.com/cluaiz/cluaiz.git $SRC
    cd $SRC && git checkout -q --detach && git fetch -q -f $R/mu.bundle feat/multi-user:feat/multi-user && git checkout -q -f feat/multi-user
    pin=$(git ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')
    [ -d engine/llama/llama.cpp/.git ] || { rm -rf engine/llama/llama.cpp; git clone -q https://github.com/cluaiz/llama.cpp.git engine/llama/llama.cpp; }
    git -C engine/llama/llama.cpp fetch -q origin $pin 2>/dev/null; git -C engine/llama/llama.cpp checkout -q -f $pin
    if [ "$2" = gpu ]; then export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda CUDA_ARCHITECTURES=89; FEAT=""; else FEAT="--no-default-features"; fi
    /usr/bin/time -v cargo build -p cmd --release $FEAT > $OUT/build.log 2>&1; echo "exit $?" >> $OUT/build.log; tail -2 $OUT/build.log
    git log --oneline -1 > $OUT/commit.txt ;;
  buildbase)
    cd $SRC && base=${BASE:-94b70f17}
    git checkout -q -f $base && cargo build -p cmd --release --no-default-features > $OUT/build_base.log 2>&1; echo "exit $?" >> $OUT/build_base.log
    mkdir -p $R/base && cp -a target/release/cluaiz target/release/*.so* $R/base/ 2>/dev/null; git checkout -q -f feat/multi-user
    cargo build -p cmd --release --no-default-features >> $OUT/build.log 2>&1; echo "exit $? (rebuilt new)" >> $OUT/build.log; tail -1 $OUT/build_base.log ;;
  golden)
    G=$SRC/test/cloud/runs/2026-12-06-run109-tool-parse/scripts; GH=$R/golden_home
    if [ ! -d $GH/models ]; then mkdir -p $GH
      for m in unsloth/Qwen3-0.6B-GGUF:Q4_K_M unsloth/Qwen3.5-0.8B-GGUF:Q4_K_M unsloth/Qwen3.5-2B-MTP-GGUF:Q4_K_M; do
        CLUAIZ_HOME=$GH CLUAIZ_NONINTERACTIVE=1 $BIN pull $m < /dev/null >> $OUT/golden_pull.out 2>&1; done; fi
    cd $OUT
    for n in 1 2; do
      CLUAIZ_BIN=$R/base/cluaiz RUN_HOME=$GH python3 $G/golden.py golden_base_$n cpu > golden_base_$n.out 2>&1
      CLUAIZ_BIN=$BIN RUN_HOME=$GH python3 $G/golden.py golden_new_$n cpu > golden_new_$n.out 2>&1
    done
    python3 $G/compare.py golden_base_1.json golden_base_2.json > compare_base_base.out
    python3 $G/compare.py golden_base_1.json golden_new_1.json > compare_base_new.out
    python3 $G/compare.py golden_new_1.json golden_new_2.json > compare_new_new.out
    tail -1 compare_*.out ;;
  pull2)
    CLUAIZ_HOME=$HOME_M CLUAIZ_NONINTERACTIVE=1 $BIN pull unsloth/Qwen3-1.7B-GGUF:Q4_K_M < /dev/null > $OUT/pull2.out 2>&1; tail -2 $OUT/pull2.out ;;
  speed)
    # Old and new build alternating, one user, slots 1; then the new build with slots 4 (a lone user on the
    # shared-step path)
    for r in $(seq ${2:-3}); do
      for b in base new new4; do
        if [ $b = base ]; then B=$R/base/cluaiz; else B=$BIN; fi
        if [ $b = new4 ]; then settings 4 0 64 0; else settings 1 0 64 0; fi
        BIN_SAVE=$BIN; BIN=$B; serve speed_${b}_$r; BIN=$BIN_SAVE
        python3 $S/speed.py $MODEL ${b}_r$r >> $OUT/speed.out 2>&1
        stop
      done
    done
    cat $OUT/speed.out ;;
  pull)
    mkdir -p $HOME_M; CLUAIZ_HOME=$HOME_M CLUAIZ_NONINTERACTIVE=1 $BIN pull unsloth/Qwen3-0.6B-GGUF:Q4_K_M < /dev/null > $OUT/pull.out 2>&1; tail -2 $OUT/pull.out ;;
  ladder)
    settings $3 $4 500 $([ $GPU = 1 ] && echo -1 || echo 0); serve ladder_$2
    python3 $S/multi_load.py $MODEL $5 ${ROUNDS:-3} ${MAX:-128} > $OUT/ladder_$2.out 2>&1
    nvidia-smi --query-gpu=memory.used --format=csv >> $OUT/ladder_$2.out 2>/dev/null
    stop; grep level $OUT/ladder_$2.out ;;
  edge)
    settings $2 1024 4 $([ $GPU = 1 ] && echo -1 || echo 0); serve edge
    MODEL2=qwen3-1.7b-gguf-Q4_K_M python3 $S/edge.py $MODEL $2 4 > $OUT/edge.out 2>&1; echo "exit $?" >> $OUT/edge.out; stop; cat $OUT/edge.out | cut -c1-300 ;;
  soak)
    settings $2 1024 500 $([ $GPU = 1 ] && echo -1 || echo 0); serve soak
    python3 $S/soak.py $MODEL $3 $4 $PID > $OUT/soak.out 2>&1; stop; tail -3 $OUT/soak.out ;;
esac
echo "STEP_DONE $1"
