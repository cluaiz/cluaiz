#!/usr/bin/env bash
# lin-chain.sh: the branch's program, main's program (96dc2e84), then the tests of the changed crates, of the
# crates above them, and the list of the GitHub job "Rust tests"
cd /mnt/r186; O=/mnt/r186/out
[ -d src ] || git clone -q https://github.com/cluaiz/cluaiz src
. /mnt/r186/env.sh; git fetch -q ../fix.bundle fix/foreign-exception-abort; git checkout -q --detach FETCH_HEAD; git submodule update --init --depth 1 engine/llama/llama.cpp > /dev/null 2>&1
{ git log --oneline -11; git submodule status; rustc --version; } > $O/source.txt 2>&1
N="--release --locked --no-default-features"
run() { local n=$1; shift; "$@" > $O/$n.log 2>&1; echo "EXIT $?" >> $O/$n.log; }
keep() { mkdir -p /mnt/r186/$1; cp -L $CARGO_TARGET_DIR/release/cluaiz $CARGO_TARGET_DIR/release/*.so* /mnt/r186/$1/; }
run build-after cargo build $N -p cmd; keep after; touch $O/after.done
git checkout -q 96dc2e84; run build-before cargo build $N -p cmd; keep before; touch $O/before.done
git checkout -q FETCH_HEAD
run test-llama cargo test $N -p llama-engine --no-fail-fast
run test-runtime cargo test $N -p cluaiz-runtime --no-fail-fast
run test-api cargo test $N -p cluaiz-api --no-fail-fast
run test-above cargo test $N -p cmd -p cluaiz-automation-host --no-fail-fast
run test-ci cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast
run test-cep cargo test --release --locked -p cluaiz-cep -- --test-threads=1
run test-wave-b cargo test --manifest-path test/cep/wave_b/Cargo.toml
touch $O/tests.done
