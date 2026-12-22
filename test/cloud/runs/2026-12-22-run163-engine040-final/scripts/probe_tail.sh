#!/usr/bin/env bash
set -euo pipefail
export PATH="/home/<user>/r163/node22/bin:$PATH"
export TMPDIR="/home/<user>/r163/tmp"
export CLUAIZ_ALLOW_HEAVY_TESTS="authorized-test-vm"
export QA040_DB_FIXTURE_ONLY="fixture040"
export QA040_POSTGRES_DSN="postgresql://fixture040_ro:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_POSTGRES_WRITE_DSN="postgresql://fixture040_rw:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_MYSQL_DSN="mysql://fixture040_ro:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MYSQL_WRITE_DSN="mysql://fixture040_rw:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MONGODB_DSN="mongodb://fixture040_ro:<fixture-pass>@127.0.0.1:27017/fixture040?authSource=fixture040"
export QA040_MONGODB_WRITE_DSN="mongodb://fixture040_rw:<fixture-pass>@127.0.0.1:27017/fixture040?authSource=fixture040"
export CLUAIZ_PORT="8011"
export QA040_BROWSER_BIN="/usr/local/bin/agent-browser"

HOME_DIR=$(ls -dt /home/<user>/r163/tmp/cluaiz-web040.* | head -n 1)
export CLUAIZ_HOME="$HOME_DIR"
rm -rf /home/<user>/r163/probe_out
mkdir -p /home/<user>/r163/probe_out

echo "=== 1. DATABASES.CJS ==="
set +e
node /home/<user>/r163/engine/test/cloud/remote/web_api040/databases.cjs /home/<user>/r163/tools /home/<user>/r163/probe_out/databases > /home/<user>/r163/probe_out/databases.log 2>&1
echo "DATABASES_EXIT=$?"
tail -n 20 /home/<user>/r163/probe_out/databases.log

echo "=== 2. BROWSER.CJS ==="
node /home/<user>/r163/engine/test/cloud/remote/web_api040/browser.cjs "$QA040_BROWSER_BIN" /home/<user>/r163/tools/mcp/browser/package.json /home/<user>/r163/probe_out/browser > /home/<user>/r163/probe_out/browser.log 2>&1
echo "BROWSER_EXIT=$?"
tail -n 20 /home/<user>/r163/probe_out/browser.log

echo "=== 3. QWEN3.5-4B MODEL PROBE ==="
MDEST="$CLUAIZ_HOME/models/chat/qwen3.5-4b-gguf-Q4_K_M"
mkdir -p "$MDEST"
ln -f /home/<user>/ch-run64/models/chat/qwen3.5-4b-gguf-Q4_K_M/Qwen3.5-4B-Q4_K_M.gguf "$MDEST/"
ln -f /home/<user>/ch-run64/models/chat/qwen3.5-4b-gguf-Q4_K_M/mmproj-F16.gguf "$MDEST/"
cp -f /home/<user>/ch-run64/models/chat/qwen3.5-4b-gguf-Q4_K_M/model_manifest.json "$MDEST/"
export QA040_MODEL="qwen3.5-4b-gguf-Q4_K_M"
export QA040_PROBE_OUT="/home/<user>/r163/probe_out/model"

cd "$CLUAIZ_HOME"
/home/<user>/r163/engine/target/debug/cluaiz permission port 8011 || true
/home/<user>/r163/engine/target/debug/cluaiz serve > /home/<user>/r163/probe_out/server.log 2>&1 &
SPID=$!
trap 'kill $SPID 2>/dev/null || true; wait $SPID 2>/dev/null || true' EXIT

TOK=$(cat "$CLUAIZ_HOME/session.token")
READY=0
for i in $(seq 1 60); do
  if curl -sf -H "Authorization: Bearer $TOK" -H "Content-Type: application/json" \
    -d '{"jsonrpc":"2.0","id":1,"method":"rpc.discover","params":{}}' \
    http://127.0.0.1:8011/v1/cep >/dev/null; then
    READY=1
    break
  fi
  sleep 1
done
echo "SERVER_READY=$READY"
node /home/<user>/r163/probe_qwen4b.cjs > /home/<user>/r163/probe_out/model.log 2>&1
echo "MODEL_PROBE_EXIT=$?"
cat /home/<user>/r163/probe_out/model.log
set -e
