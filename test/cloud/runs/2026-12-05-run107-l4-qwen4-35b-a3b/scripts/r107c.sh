#!/usr/bin/env bash
# Run 107, third pass:
#   relbench  `cluaiz bench` of the released 0.2.0 binary on run 89's case, this VM, same script (A/B with this build's C-auto)
#   tests     the Engine test suite on this build (cargo test --workspace --release)
set -uo pipefail
R=~/r104; OUT=$R/out; SRC=$R/src; export HOG=$SRC/test/cloud/remote/vram_hog.py
step() { echo "== $(date -u +%FT%TZ) $*" | tee -a "$OUT/steps.log"; }
only() { [ -z "${PARTS:-}" ] || [[ " $PARTS " == *" $1 "* ]]; }
if only relbench; then
  step "release 0.2.0 bench, run 89 case"
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$HOME/r89/cz/cluaiz PROMPTS=$SRC/cmd/src/cli/data/bench_mtp_prompts.json \
      BASE_HOME=$HOME/r89/base HOMES=$R/homesRel ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M \
      CLUAIZ_MODEL_ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M NCMOE=48 CONFIGS="C-auto C-auto-serve" TEXT_PP=512,2048 ROUNDS=3
    bash $SRC/test/cloud/remote/ssd_prefetch/run_case_g.sh $OUT/regress_rel > $OUT/regress_rel.out 2>&1 )
fi
if only tests; then
  step "cargo test --workspace --release"
  ( cd $SRC && source ~/.cargo/env && export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda &&
    cargo test --workspace --release --no-fail-fast > $OUT/cargo_test.log 2>&1; echo "rc $?" >> $OUT/cargo_test.log )
  grep -E "^test result|FAILED|panicked" $OUT/cargo_test.log > $OUT/cargo_test_summary.txt
fi
step "pass 3 done"
