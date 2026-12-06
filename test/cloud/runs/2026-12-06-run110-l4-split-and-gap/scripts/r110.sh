#!/usr/bin/env bash
# Run 110 on the L4: run 89's case (Qwen3-30B-A3B Q4_K_M, 8 GB VRAM free, 12 GB RAM cgroup, page cache dropped,
# serve with four prompts + pp512/pp2048, and bench; 3 rounds) for release 0.2.0, cff85662, d4d6542a and HEAD,
# with the same script as run 107 section 5. Isolated homes under ~/r110/homes*, port 8011.
set -uo pipefail
R=~/r104; SRC=$R/src; OUT=${OUT:-~/r110/out}; rm -rf $OUT ~/r110/homes_*; mkdir -p $OUT
export HOG=$SRC/test/cloud/remote/vram_hog.py
step() { echo "== $(date -u +%FT%TZ) $*" | tee -a "$OUT/steps.log"; }
nvidia-smi --query-gpu=timestamp,power.draw,utilization.gpu,memory.used --format=csv,noheader -lms 1000 >> "$OUT/power.csv" &
PWR=$!; trap 'kill $PWR 2>/dev/null' EXIT
git -C $SRC checkout -q -f e3210e01   # the scripts (run_case_g.sh, prompts) from HEAD for every binary
for b in ${BINS:-rel cff85662 d4d6542a e3210e01}; do
  if [ $b = rel ]; then BIN=$HOME/r89/cz/cluaiz; else BIN=$HOME/r110/bin/$b/cluaiz; fi
  step "$b: run 89 case"
  "$BIN" --version > $OUT/version_$b.txt 2>&1
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$BIN PROMPTS=$SRC/cmd/src/cli/data/bench_mtp_prompts.json \
      BASE_HOME=$HOME/r89/base HOMES=$HOME/r110/homes_$b ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M \
      CLUAIZ_MODEL_ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M NCMOE=48 CONFIGS="C-auto-serve C-auto" TEXT_PP=512,2048 ROUNDS=3
    bash $SRC/test/cloud/remote/ssd_prefetch/run_case_g.sh $OUT/regress_$b > $OUT/regress_$b.out 2>&1 )
done
step "all done"
echo R110_DONE
