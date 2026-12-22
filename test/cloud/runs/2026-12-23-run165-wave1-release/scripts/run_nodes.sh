#!/usr/bin/env bash
# T1, T2 (flow, servers under bwrap) and T6
set -uo pipefail
. "$HOME/r165/scripts/env.sh"; . "$R/scripts/server.sh"; fixture_env
export R165_OUT="$OUT/nodes"; rm -rf "$R165_OUT"; mkdir -p "$R165_OUT"
start_home nodes
rm -f "$R/watch.stop"; python3 "$R/scripts/bwrap_watch.py" "$R165_OUT/bwrap_watch.json" "$R/watch.stop" & W=$!
start_server "$R165_OUT/server.log" || exit 2
node "$R/scripts/nodes.cjs" > "$R165_OUT/run.log" 2>&1; echo "NODES_EXIT=$?" >> "$R165_OUT/run.log"
touch "$R/watch.stop"; wait $W
stop_server
echo "OS_ERROR_30_IN_SERVER_LOG=$(grep -c 'os error 30' "$R165_OUT/server.log")" >> "$R165_OUT/run.log"
