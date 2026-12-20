set -eu
export CLUAIZ_HOME="$PWD/router150" CLUAIZ_PORT=8011 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3
dir="$CLUAIZ_HOME/tools/plugins"
mkdir -p "$dir/http-request" "$dir/web-search" "$CLUAIZ_HOME/models/chat"
for model in home/models/chat/qwen3-4b-*; do
  dest="$CLUAIZ_HOME/models/chat/$(basename "$model")"
  mkdir -p "$dest"
  for weight in "$model"/*.gguf; do test -f "$dest/$(basename "$weight")" || ln "$weight" "$dest/"; done
  cp "$model"/{config,model_manifest}.json "$dest/"
done
for plugin in http-request web-search; do
  cp "$plugin-150.json" "$dir/$plugin/package.json"
  cp "plugin/target/wasm32-unknown-unknown/release/cluaiz_plugin_${plugin//-/_}.wasm" "$dir/$plugin/"
done
cp router150.rs engine145/api/tests/
cd engine145
cargo test -p cluaiz-api --no-default-features --test router150 -- --nocapture
