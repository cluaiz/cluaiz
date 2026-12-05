#!/usr/bin/env bash
# Run 106 on a VM: golden outputs of the generation loop before and after the native/stream split, both
# builds on the same commit and the same llama.cpp fork commit (CPU build, --no-default-features unless
# FEATURES is set). Usage: bash run106_vm.sh   (repo in ~/cluaiz at HEAD; split_new.tgz in ~)
set -x
source ~/.cargo/env
OUT=~/out106; mkdir -p $OUT
export RUN_HOME=~/homes/g6 CLUAIZ_NONINTERACTIVE=1
sudo apt-get install -yq python3-pil > /dev/null 2>&1
cd ~/cluaiz && git submodule update --init engine/llama/llama.cpp > $OUT/submodule.out 2>&1
git log --oneline -1 > $OUT/commit.out; git -C engine/llama/llama.cpp log --oneline -1 >> $OUT/commit.out
F=${FEATURES:---no-default-features}
# A: the commit as it is (stream/mod.rs, the code before the split)
CARGO_TARGET_DIR=~/target-a cargo build -p cmd --release $F > $OUT/build_a.out 2>&1; echo "exit $?" >> $OUT/build_a.out
if [ ! -d $RUN_HOME/models ]; then
  mkdir -p $RUN_HOME
  for m in unsloth/Qwen3-0.6B-GGUF:Q4_K_M unsloth/Qwen3.5-0.8B-GGUF:Q4_K_M unsloth/Qwen3.5-2B-MTP-GGUF:Q4_K_M; do
    CLUAIZ_HOME=$RUN_HOME ~/target-a/release/cluaiz pull $m < /dev/null >> $OUT/pull.out 2>&1
  done
fi
# B: the split (the stream folder and the run scripts from split_new.tgz)
tar xzf ~/split_new.tgz -C ~/cluaiz
S=~/cluaiz/test/cloud/runs/2026-12-05-run106-stream-split/scripts
sed -i 's/\r$//' $S/*.py
DEV=${DEVICE:-cpu}
for n in 1 2; do CLUAIZ_BIN=~/target-a/release/cluaiz python3 $S/golden.py $OUT/golden_before_${DEV}_$n $DEV > $OUT/golden_before_${DEV}_$n.out 2>&1; done
CARGO_TARGET_DIR=~/target-b cargo build -p cmd --release $F > $OUT/build_b.out 2>&1; echo "exit $?" >> $OUT/build_b.out
for n in 1 2; do CLUAIZ_BIN=~/target-b/release/cluaiz python3 $S/golden.py $OUT/golden_after_${DEV}_$n $DEV > $OUT/golden_after_${DEV}_$n.out 2>&1; done
python3 $S/compare.py $OUT/golden_before_${DEV}_1.json $OUT/golden_before_${DEV}_2.json > $OUT/compare_before_before.out
python3 $S/compare.py $OUT/golden_before_${DEV}_1.json $OUT/golden_after_${DEV}_1.json > $OUT/compare_before_after.out
python3 $S/compare.py $OUT/golden_after_${DEV}_1.json $OUT/golden_after_${DEV}_2.json > $OUT/compare_after_after.out
echo RUN106_DONE
