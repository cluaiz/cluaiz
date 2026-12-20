set -eu
source "$HOME/.cargo/env"
export RUN_DIR="$PWD" CLUAIZ_HOME="$PWD/home149" CLUAIZ_PORT=8011
mkdir -p logs149 home149 http149
tar --touch -xzf checked149.tgz -C http149
cp net149c.rs engine145/agents/src/plugins/net.rs
cp test_http_reads.rs engine145/agents/src/plugins/
cp live149b.rs engine145/agents/tests/live149b.rs
export CARGO_TARGET_DIR="$PWD/plugin/target"
(cd http149 && cargo test --locked) >logs149/native.log 2>&1
(cd http149 && cargo build --release --locked --target wasm32-unknown-unknown) >logs149/build.log 2>&1
sha256sum plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_http_request.wasm >logs149/machine.txt
unset CARGO_TARGET_DIR
cd engine145
git hash-object agents/src/plugins/net.rs agents/src/plugins/test_http_reads.rs >>../logs149/machine.txt
cargo test -p cluaiz-agents --lib plugins::net:: >../logs149/network.log 2>&1
cargo test -p cluaiz-agents --test live149b >../logs149/live.log 2>&1
