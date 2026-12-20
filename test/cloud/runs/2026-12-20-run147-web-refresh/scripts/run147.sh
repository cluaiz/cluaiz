set -eu
source "$HOME/.cargo/env"
export RUN_DIR="$PWD" CLUAIZ_HOME="$PWD/home147" CLUAIZ_PORT=8011
mkdir -p logs147 home147 refresh147
tar xzf final147.tgz -C refresh147
cp live147.rs engine145/agents/tests/live147.rs
export CARGO_TARGET_DIR="$PWD/plugin/target"
(cd refresh147 && cargo test --locked) >logs147/native.log 2>&1
(cd refresh147 && cargo build --release --locked --target wasm32-unknown-unknown) >logs147/build.log 2>&1
sha256sum plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm >logs147/machine.txt
unset CARGO_TARGET_DIR
cd engine145
git hash-object agents/src/plugins/net.rs >>../logs147/machine.txt
cargo test -p cluaiz-agents --lib plugins::net:: >../logs147/network.log 2>&1
cargo test -p cluaiz-agents --test live147 >../logs147/live.log 2>&1
