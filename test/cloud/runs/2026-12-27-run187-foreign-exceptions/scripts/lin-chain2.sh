#!/usr/bin/env bash
# lin-chain2.sh: as lin-chain.sh, with the two commits this run added; "after" of lin-chain.sh is the branch as it came
O=/mnt/r186/out; until [ -e $O/before.done ]; do sleep 5; done
pkill -f lin-chain.sh; pkill cargo; sleep 2; mv /mnt/r186/after /mnt/r186/came
. /mnt/r186/env.sh; git fetch -q ../fix2.bundle fix/foreign-exception-abort; git checkout -q --detach FETCH_HEAD
{ git log --oneline -13; git status --short; } > $O/source-fixed.txt 2>&1
N="--release --locked --no-default-features"
run() { local n=$1; shift; "$@" > $O/$n.log 2>&1; echo "EXIT $?" >> $O/$n.log; }
run build-fixed cargo build $N -p cmd; mkdir -p /mnt/r186/fixed; cp -L $CARGO_TARGET_DIR/release/cluaiz $CARGO_TARGET_DIR/release/*.so* /mnt/r186/fixed/; touch $O/fixed.done
run test-llama cargo test $N -p llama-engine --no-fail-fast
run test-runtime cargo test $N -p cluaiz-runtime --no-fail-fast
run test-api cargo test $N -p cluaiz-api --no-fail-fast
run test-above cargo test $N -p cmd -p cluaiz-automation-host --no-fail-fast
run test-ci cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast
run test-cep cargo test --release --locked -p cluaiz-cep -- --test-threads=1
run test-wave-b cargo test --manifest-path test/cep/wave_b/Cargo.toml
touch $O/tests.done
