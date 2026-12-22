#!/usr/bin/env bash
# T3 E4: the committed installed.cjs through server.cjs, phi-4-mini, no refund fixture (it stops there: E5 is BLOCKED).
# prepare-and-check.sh is not used: it demands the refund fixture first and builds the dev profile.
set -uo pipefail
. "$HOME/r165/scripts/env.sh"; . "$R/scripts/server.sh"; fixture_env
export QA040_RESULTS="$OUT/t3"; rm -rf "$QA040_RESULTS"; mkdir -p "$QA040_RESULTS"
start_home cluaiz-web040.r165
rm -rf "$CLUAIZ_HOME/tools/mcp/browser"   # as prepare-and-check.sh sets the home up
export QA040_MODEL=phi-4-mini-instruct-gguf-Q4_K_M
mkdir -p "$CLUAIZ_HOME/models/chat/$QA040_MODEL"
ln "$HOME/ch/models/chat/$QA040_MODEL"/*.gguf "$CLUAIZ_HOME/models/chat/$QA040_MODEL/"
cp "$HOME/ch/models/chat/$QA040_MODEL"/{config,model_manifest}.json "$CLUAIZ_HOME/models/chat/$QA040_MODEL/"
unset QA040_REFUND_FIXTURE
node "$R/engine/test/cloud/remote/web_api040/server.cjs" "$BIN" > "$QA040_RESULTS/installed-router.log" 2>&1
echo "SERVER_CJS_EXIT=$?" >> "$QA040_RESULTS/installed-router.log"
clean "$QA040_RESULTS/server.log"
