# Sourced: start_home <name>, start_server <log>, stop_server. Port 8011, isolated home, the release exe.
start_home() {
  export CLUAIZ_HOME="$R/homes/$1" CLUAIZ_PORT=8011
  rm -rf "$CLUAIZ_HOME"; mkdir -p "$CLUAIZ_HOME/tools/plugins" "$CLUAIZ_HOME/tools/mcp"
  for p in web-search http-request; do cp -r "$R/wasm/$p" "$CLUAIZ_HOME/tools/plugins/"; done
  for m in browser sql-database sql-database-write mongodb mongodb-write; do
    mkdir -p "$CLUAIZ_HOME/tools/mcp/$m"; cp "$R/cluaiz-tools/mcp/$m/package.json" "$CLUAIZ_HOME/tools/mcp/$m/"; done
}
start_server() {
  SLOG="$1"; cd "$CLUAIZ_HOME"
  "$BIN" permission port 8011 > /dev/null 2>&1
  "$BIN" serve > "$SLOG" 2>&1 & SPID=$!
  for i in $(seq 1 90); do
    [ -f session.token ] && curl -sf -H "Authorization: Bearer $(cat session.token)" -H 'Content-Type: application/json' \
      -d '{"jsonrpc":"2.0","id":1,"method":"rpc.discover","params":{}}' http://127.0.0.1:8011/v1/cep > /dev/null && { echo SERVER_READY; return 0; }
    sleep 1; done
  echo SERVER_NOT_READY; return 1
}
stop_server() { kill "$SPID" 2>/dev/null; wait "$SPID" 2>/dev/null; clean "$SLOG"; }
clean() { node "$R/engine/test/cloud/remote/web_api040/redact.cjs" "$1" "$CLUAIZ_HOME" "$R/engine" "$R/cluaiz-tools"; sed -i "s#$HOME#/home/<user>#g; s#$(id -un)#<user>#g" "$1"; }
