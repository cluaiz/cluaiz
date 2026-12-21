#!/usr/bin/env bash
# Run later on the authorized test VM. This script never starts or stops a VM.
set -euo pipefail
test "${CLUAIZ_ALLOW_HEAVY_TESTS:-}" = authorized-test-vm || { echo 'Heavy checks require the authorized test VM'; exit 2; }
test "$(uname -s)" = Linux
test -n "${QA040_MODEL_DIR:-}" && test -n "${QA040_MODEL:-}" || { echo "Existing model folder and exact id required"; exit 2; }
engine=$(realpath "${1:?Engine checkout}")
tools=$(realpath "${2:?Tools checkout}")
export QA040_MODEL_DIR QA040_BROWSER_BIN
QA040_MODEL_DIR=$(realpath "$QA040_MODEL_DIR")
QA040_BROWSER_BIN=$(realpath "${QA040_BROWSER_BIN:?Existing manifest-pinned browser binary required}")
out=$(realpath -m "${3:?fresh results directory}")
preflight=$(node "$engine/test/cloud/remote/web_api040/batch-preflight.cjs" "$engine" "$tools" "$out")
node "$engine/test/cloud/remote/web_api040/refund.cjs" "${QA040_REFUND_FIXTURE:-}"
if test -n "${QA040_DB_FIXTURE_ONLY:-}"; then
  test "$QA040_DB_FIXTURE_ONLY" = fixture040 || { echo 'Unknown database fixture opt-in'; exit 2; }
  node "$engine/test/cloud/remote/web_api040/db-fixture.cjs"
fi
test ! -e "$out" || { echo 'Refusing to reuse results'; exit 2; }
mkdir -p "$out"
printf '%s\n' "$preflight" >"$out/preflight.json"
sha256sum "$QA040_BROWSER_BIN" | cut -d' ' -f1 >"$out/browser-sha256.txt"
export CLUAIZ_HOME
CLUAIZ_HOME=$(mktemp -d "${TMPDIR:-/tmp}/cluaiz-web040.XXXXXXXX")
export CLUAIZ_PORT=8011 CARGO_BUILD_JOBS=3 CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
export QA040_RESULTS="$out"
test "$CLUAIZ_HOME" != "$HOME/.cluaiz"
log() {
  local label=$1
  shift
  local status=0
  "$@" >"$out/$label.log" 2>&1 || status=$?
  # Keep failures too. Remove machine paths and identities before collection.
  node "$engine/test/cloud/remote/web_api040/redact.cjs" "$out/$label.log" "$CLUAIZ_HOME" "$engine" "$tools"
  printf '%s exit=%s\n' "$label" "$status" | tee -a "$out/exits.txt"
  return "$status"
}
{
  git -C "$engine" rev-parse HEAD
  git -C "$engine" status --short
  git -C "$tools" rev-parse HEAD
  git -C "$tools" status --short
  rustc --version
  cargo --version
  node --version
  git -C "$engine" diff --binary HEAD | sha256sum
  git -C "$tools" diff --binary HEAD | sha256sum
} >"$out/source.txt"
node "$engine/test/cloud/remote/web_api040/sources.cjs" "$engine" "$tools" "$out/source-hashes.json"
for plugin in web-search http-request; do
  cd "$tools/plugins/$plugin"
  log "$plugin-native" cargo test --locked
  log "$plugin-wasm" cargo build --release --locked --target wasm32-unknown-unknown
  file="cluaiz_plugin_${plugin//-/_}.wasm"
  dest="$CLUAIZ_HOME/tools/plugins/$plugin"
  mkdir -p "$dest"
  cp package.json "$dest/package.json"
  cp "target/wasm32-unknown-unknown/release/$file" "$dest/$file"
  built=$(sha256sum "target/wasm32-unknown-unknown/release/$file" | cut -d' ' -f1)
  installed=$(sha256sum "$dest/$file" | cut -d' ' -f1)
  test "$built" = "$installed"
  printf '%s built=%s installed=%s\n' "$plugin" "$built" "$installed" >>"$out/artifacts.txt"
done
if test "${QA040_DB_FIXTURE_ONLY:-}" = fixture040; then
  for name in mongodb sql-database mongodb-write sql-database-write; do
    dest="$CLUAIZ_HOME/tools/mcp/$name"
    mkdir -p "$dest"
    cp "$tools/mcp/$name/package.json" "$dest/package.json"
  done
fi
cd "$engine"
log engine-build cargo build -p cmd
engine_sha=$(sha256sum "$engine/target/debug/cluaiz" | cut -d' ' -f1)
printf 'engine built=%s selected_server=%s\n' "$engine_sha" "$engine_sha" >>"$out/artifacts.txt"
node "$engine/test/cloud/remote/web_api040/sources.cjs" "$engine" "$tools" "$out/source-hashes-after.json"
cmp "$out/source-hashes.json" "$out/source-hashes-after.json" || { echo 'Source inputs changed during build; refusing mixed-artifact evidence'; exit 2; }
log plugin-host cargo test --locked -p cluaiz-agents --lib plugins::
log mcp-host cargo test --locked -p cluaiz-agents --lib mcp::
log automation-core cargo test --locked -p cluaiz-automation
log automation-host cargo test --locked -p cluaiz-automation-host --lib cross_project::
log automation-http cargo test --locked -p cluaiz-automation-host --lib http::tests::
log automation-database cargo test --locked -p cluaiz-automation-host --lib database::tests::
log api-tools cargo test --locked -p cluaiz-api --no-default-features --test cep_tools_contract
model_source=$(realpath "$QA040_MODEL_DIR")
case "$model_source/" in "$HOME/.cluaiz/"*) echo 'Owner model home is forbidden'; exit 2;; esac
model_dest="$CLUAIZ_HOME/models/chat/$(basename "$model_source")"
mkdir -p "$model_dest"
found_weight=false
while IFS= read -r -d '' weight; do ln "$weight" "$model_dest/"; found_weight=true; done < <(find "$model_source" -maxdepth 1 -type f -name '*.gguf' -print0)
$found_weight || { echo 'Test model weights missing'; exit 2; }
for metadata in config.json model_manifest.json; do cp "$model_source/$metadata" "$model_dest/$metadata"; done
log installed-router node "$engine/test/cloud/remote/web_api040/server.cjs" "$engine/target/debug/cluaiz"
test "$(sha256sum "$engine/target/debug/cluaiz" | cut -d' ' -f1)" = "$engine_sha"
printf 'engine tested=%s\n' "$engine_sha" >>"$out/artifacts.txt"
if test "${QA040_DB_FIXTURE_ONLY:-}" = fixture040; then
  log database-read-caps node "$engine/test/cloud/remote/web_api040/databases.cjs" "$tools" "$out/databases"
fi
log browser-matrix node "$engine/test/cloud/remote/web_api040/browser.cjs" "$QA040_BROWSER_BIN" "$tools/mcp/browser/package.json" "$out/browser"
printf '{"batch":"passed","database_fixture":"%s","platform_acceptance":"pending"}\n' "${QA040_DB_FIXTURE_ONLY:-not_requested}" >"$out/batch.json"
printf 'Current plugins installed in isolated home. Integration must use this same home.\n' >"$out/prepared.txt"
# No success claim for model/browser/database acceptance: each has its own assertions.
# The temporary home is retained for debugging; never collect its token or settings.
