set -eu
source ~/.cargo/env
mkdir -p logs151
tar --touch -xzf batch151.tgz
export CLUAIZ_HOME="$PWD/home151" CLUAIZ_PORT=8011 CARGO_BUILD_JOBS=3 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CLUAIZ_HOME"
cd http151
export CARGO_TARGET_DIR="$PWD/../plugin/target"
cargo test --locked >../logs151/batch.log 2>&1
cargo build --release --locked --target wasm32-unknown-unknown >../logs151/plugin.log 2>&1
unset CARGO_TARGET_DIR
cd ../engine145
cargo test -p cluaiz-agents --lib plugins:: >../logs151/host.log 2>&1
cd ..
grep 'test result:' logs151/{batch,host}.log
