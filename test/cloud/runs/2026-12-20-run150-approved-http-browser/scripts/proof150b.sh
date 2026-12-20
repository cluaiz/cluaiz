set -eu
cd engine145
tar --touch -xzf ../all150b.tgz
export CLUAIZ_HOME="$HOME/web04/scope150" CLUAIZ_PORT=8011 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3
export HTTP_WASM="$HOME/web04/plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_http_request.wasm"
mkdir -p "$CLUAIZ_HOME"
cp ../scope150.rs agents/tests/scope150.rs
cp ../wire150.rs agents/src/plugins/wire150.rs
sed -i '/include!("test_http_once.rs");/a    include!("wire150.rs");' agents/src/plugins/net.rs
cargo test -p cluaiz-agents --test scope150 > ../logs150/scope-b.log 2>&1
cargo test -p cluaiz-agents --lib plugins:: -- --nocapture > ../logs150/wire-b.log 2>&1
tar --touch -xzf ../all150b.tgz
cargo test -p cluaiz-api --no-default-features --lib cep:: > ../logs150/api-final-b.log 2>&1
grep -h 'test result:' ../logs150/{wire-b,scope-b,api-final-b}.log
df -h .
