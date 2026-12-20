set -eu
source "$HOME/.cargo/env"
export RUN_DIR="$PWD" CLUAIZ_HOME="$PWD/home146" CLUAIZ_PORT=8011
mkdir -p logs146 home146 sitemap
tar xzf final146.tgz -C sitemap
cp live146.rs engine145/agents/tests/live146.rs
export CARGO_TARGET_DIR="$PWD/plugin/target"
(cd sitemap && cargo test --locked) >logs146/native.log 2>&1
(cd sitemap && cargo build --release --locked --target wasm32-unknown-unknown) >logs146/build.log 2>&1
sha256sum plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm >logs146/machine.txt
unset CARGO_TARGET_DIR
cd engine145
git hash-object agents/src/plugins/net.rs >>../logs146/machine.txt
cargo test -p cluaiz-agents --test live146 >../logs146/live.log 2>&1
