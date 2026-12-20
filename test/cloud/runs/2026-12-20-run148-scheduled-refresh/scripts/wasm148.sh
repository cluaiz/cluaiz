set -eu
source "$HOME/.cargo/env"
export CLUAIZ_HOME="$PWD/capture-home148" CLUAIZ_PORT=8011 CARGO_TARGET_DIR="$PWD/plugin/target"
mkdir fixture148
tar xzf final147.tgz -C fixture148
sed -n '1,/^}/p' fixture148/src/host.rs >fixture148/src/test_http.rs
cat fixture148.rs >>fixture148/src/test_http.rs
sed -i 's/^mod host;$/#[path="test_http.rs"] mod host;/' fixture148/src/lib.rs
grep -Fxq '#[path="test_http.rs"] mod host;' fixture148/src/lib.rs
(cd fixture148 && cargo build --locked --release --target wasm32-unknown-unknown) >logs148/wasm.log 2>&1
cp plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_web_search.wasm fixture148/
sha256sum fixture148/*.wasm >>logs148/machine.txt
