#!/usr/bin/env bash
# lin.sh <commit> <out>: the full test list of the Linux side, then the release build of the core
O=$2; . ~/.cargo/env; mkdir -p $O/out; cd $O
[ -d src ] || { git clone -q --shared --no-checkout /mnt/work/ready/clean src; git -C src remote set-url origin https://github.com/cluaiz/cluaiz; }
cd src; git fetch -q origin main; git fetch -q $O/eng.bundle release/0.4.0 || exit 1; git checkout -q --detach $1 || exit 1
git submodule update --init --depth 1 engine/llama/llama.cpp > $O/out/submodule.log 2>&1
{ git log --oneline -2; git status --short; git submodule status; rustc --version; } > $O/out/source.txt 2>&1
export CARGO_TARGET_DIR=${TDIR:-/dev/shm/r191/target} CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TERM_COLOR=never CLUAIZ_HOME=$O/unit-home CLUAIZ_PORT=8011; mkdir -p $CLUAIZ_HOME $CARGO_TARGET_DIR
N="--release --locked --no-default-features"
run() { local n=$1; shift; "$@" > $O/out/$n.log 2>&1; echo "EXIT $?" >> $O/out/$n.log; }
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
run llama cargo test $N -p llama-engine --no-fail-fast
run runtime cargo test $N -p cluaiz-runtime --no-fail-fast
run api cargo test $N -p cluaiz-api --no-fail-fast
run above cargo test $N -p cmd -p cluaiz-automation-host --no-fail-fast
run agents cargo test $N -p cluaiz-agents -p onnx-engine --no-fail-fast
run ci cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast
run cep cargo test --release --locked -p cluaiz-cep -- --test-threads=1
run wave-b cargo test --manifest-path test/cep/wave_b/Cargo.toml
touch $O/out/suite.done
rm -rf $CARGO_TARGET_DIR; mkdir -p $CARGO_TARGET_DIR
unset CARGO_PROFILE_RELEASE_LTO CARGO_PROFILE_RELEASE_CODEGEN_UNITS
run build-release cargo build $N -p cmd
bash .github/scripts/package_core.sh $CARGO_TARGET_DIR/release cluaiz-0.4.0-linux-x64 > $O/out/package.log 2>&1; echo "EXIT $?" >> $O/out/package.log
touch $O/out/build.done
