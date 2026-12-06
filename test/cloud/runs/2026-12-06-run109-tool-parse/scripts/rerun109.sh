# Order check: B first, then A (A rebuilt beside its libraries), golden only
source ~/.cargo/env; set -x
S=~/cluaiz/test/cloud/runs/2026-12-06-run109-tool-parse/scripts; OUT=~/out109; cd ~/cluaiz
export RUN_HOME=~/homes/g6 CLUAIZ_NONINTERACTIVE=1 CARGO_TARGET_DIR=~/target-h
pkill -f "cluaiz serve"; sleep 2
CLUAIZ_BIN=~/target-h/release/cluaiz python3 $S/golden.py $OUT/golden_b2 cpu > $OUT/golden_b2.out 2>&1
cp -r engine/llama/src /tmp/fixsrc; git stash list >/dev/null
git checkout -- engine/llama/src && touch engine/llama/src/ffi/chat_bridge.cpp engine/llama/src/ffi/chat.rs engine/llama/src/native/stream/output.rs
cargo build -p cmd --release --no-default-features > $OUT/build_a2.out 2>&1; echo "exit $?" >> $OUT/build_a2.out
pkill -f "cluaiz serve"; sleep 2
CLUAIZ_BIN=~/target-h/release/cluaiz python3 $S/golden.py $OUT/golden_a2 cpu > $OUT/golden_a2.out 2>&1
python3 $S/compare.py $OUT/golden_a2.json $OUT/golden_b2.json > $OUT/compare_a2_b2.out
python3 $S/compare.py $OUT/golden_a.json $OUT/golden_a2.json > $OUT/compare_a_a2.out
python3 $S/compare.py $OUT/golden_b.json $OUT/golden_b2.json > $OUT/compare_b_b2.out
rm -rf engine/llama/src && cp -r /tmp/fixsrc engine/llama/src && rm -rf /tmp/fixsrc
echo RERUN_DONE
