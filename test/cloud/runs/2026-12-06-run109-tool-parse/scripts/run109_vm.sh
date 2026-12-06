#!/usr/bin/env bash
# Run 109 on the build VM: HEAD (fork b13004), then HEAD with the tool-parse fix (fix.tgz); tool calls
# (tools.py) and the 14 golden cases on both. Output in ~/out109.
# Files from the tarball are touched after extraction: tar keeps their old mtimes, and cargo then skips
# the build script, so the C++ bridge is not compiled again (a first attempt of this run measured a
# stale bridge that way).
set -x
source ~/.cargo/env
OUT=~/out109; rm -rf $OUT; mkdir -p $OUT
S=~/cluaiz/test/cloud/runs/2026-12-06-run109-tool-parse/scripts
FIX="engine/llama/src/ffi/chat_bridge.cpp engine/llama/src/ffi/chat.rs engine/llama/src/native/stream/output.rs"
export RUN_HOME=~/homes/g6 CLUAIZ_NONINTERACTIVE=1 CARGO_TARGET_DIR=~/target-h
stop_servers() { pkill -f "cluaiz serve"; sleep 2; }
cd ~/cluaiz && git checkout -- engine/llama/src api/src/cep docs/api && touch $FIX api/src/cep/methods/config.rs
git log --oneline -1 > $OUT/commit.out && git -C engine/llama/llama.cpp log --oneline -1 >> $OUT/commit.out
git status --short engine >> $OUT/commit.out
cargo build -p cmd --release --no-default-features > $OUT/build_a.out 2>&1; echo "exit $?" >> $OUT/build_a.out
# A sits beside its libraries (the binary finds them through rpath $ORIGIN)
cp ~/target-h/release/cluaiz ~/target-h/release/cluaiz-a
stop_servers; CLUAIZ_BIN=~/target-h/release/cluaiz-a python3 $S/tools.py $OUT/tools_a.json 5 > $OUT/tools_a.out 2>&1
stop_servers; CLUAIZ_BIN=~/target-h/release/cluaiz-a python3 $S/golden.py $OUT/golden_a cpu > $OUT/golden_a.out 2>&1
tar xzf ~/fix.tgz -C ~/cluaiz && touch $FIX
# config.get reports engine.max_attachment_bytes (built and checked with B)
tar xzf ~/cfg.tgz -C ~/cluaiz && touch api/src/cep/methods/config.rs
git diff --stat >> $OUT/commit.out
cargo build -p cmd --release --no-default-features > $OUT/build_b.out 2>&1; echo "exit $?" >> $OUT/build_b.out
cargo test --release --no-default-features -p llama-engine --lib > $OUT/unit_llama.out 2>&1; echo "exit $?" >> $OUT/unit_llama.out
stop_servers; CLUAIZ_BIN=~/target-h/release/cluaiz python3 $S/tools.py $OUT/tools_b.json 5 > $OUT/tools_b.out 2>&1
stop_servers; CLUAIZ_BIN=~/target-h/release/cluaiz python3 $S/golden.py $OUT/golden_b cpu > $OUT/golden_b.out 2>&1
python3 $S/compare.py $OUT/golden_a.json $OUT/golden_b.json > $OUT/compare_a_b.out
stop_servers; rm -f ~/target-h/release/cluaiz-a
echo RUN109_DONE
