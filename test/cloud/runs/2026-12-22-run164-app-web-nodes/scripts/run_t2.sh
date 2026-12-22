#!/usr/bin/env bash
set -uo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export NO_COLOR=1

R="$HOME/r164"
python3 - <<'PY'
import os, signal, subprocess
me = set()
pid = os.getpid()
while pid > 1:
    me.add(pid)
    try:
        st = open(f'/proc/{pid}/stat').read().split()
        pid = int(st[st.index(next(x for x in st if x.endswith(')'))) + 2])
    except Exception:
        break
for pat in ['target/debug/cluaiz serve', 't2_real_nodes.cjs', 'dbhub', 'mongodb-mcp-server']:
    out = subprocess.run(['pgrep', '-af', pat], capture_output=True, text=True).stdout.splitlines()
    for line in out:
        p = int(line.split()[0])
        if p not in me:
            try: os.kill(p, signal.SIGTERM)
            except ProcessLookupError: pass
PY
sleep 1
rm -rf "$R/home" "$R/out/t2"
mkdir -p "$R/tmp" "$R/home/tools/plugins" "$R/home/tools/mcp" "$R/out/t2"
export TMPDIR="$R/tmp"
export CLUAIZ_HOME="$R/home"
export CLUAIZ_PORT="8011"
export R164_T2_OUT="$R/out/t2"

# Install exact Run 163 built plugins & MCP packages
for plugin in web-search http-request; do
  mkdir -p "$CLUAIZ_HOME/tools/plugins/$plugin"
  cp -f "$HOME/r163/tools/plugins/$plugin/package.json" "$CLUAIZ_HOME/tools/plugins/$plugin/package.json"
  WASM_SRC=$(find "$HOME/r163/tools/plugins/$plugin/target/wasm32-unknown-unknown/release" -maxdepth 1 -name '*.wasm' -type f | head -n 1)
  cp -f "$WASM_SRC" "$CLUAIZ_HOME/tools/plugins/$plugin/"
done
for m in browser sql-database sql-database-write mongodb mongodb-write; do
  mkdir -p "$CLUAIZ_HOME/tools/mcp/$m"
  cp -f "$HOME/r163/tools/mcp/$m/package.json" "$CLUAIZ_HOME/tools/mcp/$m/package.json"
done

export QA040_ALLOW_HEAVY_TESTS="authorized-test-vm"
export QA040_DB_FIXTURE_ONLY="fixture040"
export QA040_POSTGRES_DSN="postgres://fixture040_ro:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_POSTGRES_WRITE_DSN="postgres://fixture040_rw:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_MONGODB_DSN="mongodb://fixture040_ro:<fixture-pass>@127.0.0.1:27017/fixture040?directConnection=true"
export QA040_MONGODB_WRITE_DSN="mongodb://fixture040_rw:<fixture-pass>@127.0.0.1:27017/fixture040?directConnection=true"

cd "$CLUAIZ_HOME"
BIN="$HOME/r163/engine/target/debug/cluaiz"
"$BIN" permission port 8011 > "$R/out/t2/permission.log" 2>&1 || true
"$BIN" serve > "$R/out/t2/server_raw.log" 2>&1 &
SPID=$!
trap 'kill $SPID 2>/dev/null || true; wait $SPID 2>/dev/null || true' EXIT

TOK=""
READY=0
for i in $(seq 1 60); do
  if [ -f "$CLUAIZ_HOME/session.token" ]; then
    TOK=$(cat "$CLUAIZ_HOME/session.token")
    if curl -sf -H "Authorization: Bearer $TOK" -H "Content-Type: application/json" \
      -d '{"jsonrpc":"2.0","id":1,"method":"rpc.discover","params":{}}' \
      http://127.0.0.1:8011/v1/cep >/dev/null 2>&1; then
      READY=1
      break
    fi
  fi
  sleep 1
done
echo "T2_SERVER_READY=$READY" | tee "$R/out/t2/t2_run.log"
if [ "$READY" -ne 1 ]; then
  tail -n 30 "$R/out/t2/server_raw.log" | tee -a "$R/out/t2/t2_run.log"
  exit 2
fi

set +e
node "$R/scripts/t2_real_nodes.cjs" >> "$R/out/t2/t2_run.log" 2>&1
EC_T2=$?
set -e
echo "T2_EXIT=$EC_T2" | tee -a "$R/out/t2/t2_run.log"

kill $SPID 2>/dev/null || true
wait $SPID 2>/dev/null || true
node "$HOME/r163/engine/test/cloud/remote/web_api040/redact.cjs" "$R/out/t2/server_raw.log" "$CLUAIZ_HOME" "$HOME/r163/engine" "$HOME/r163/tools"
mv -f "$R/out/t2/server_raw.log" "$R/out/t2/server.log"
echo "T2_FINISHED $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$R/out/t2/t2_run.log"
exit $EC_T2
