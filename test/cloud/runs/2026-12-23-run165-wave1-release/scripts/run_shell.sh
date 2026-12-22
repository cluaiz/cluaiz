#!/usr/bin/env bash
# T2c: one agent shell command under bwrap (`cluaiz agent`, run_command, local model)
set -uo pipefail
. "$HOME/r165/scripts/env.sh"; . "$R/scripts/server.sh"
O="$OUT/shell"; rm -rf "$O"; mkdir -p "$O"; start_home shell
M=qwen3.5-4b-gguf-Q4_K_M; mkdir -p "$CLUAIZ_HOME/models/chat/$M" "$R/shellwork"
ln "$HOME/ch-run64/models/chat/$M"/*.gguf "$CLUAIZ_HOME/models/chat/$M/"; cp "$HOME/ch-run64/models/chat/$M"/*.json "$CLUAIZ_HOME/models/chat/$M/"
cat > "$R/shellwork/check.sh" <<'S'
echo "runtime dir: $XDG_RUNTIME_DIR"
echo "entries in host runtime folder: $(ls -A "/run/user/$(id -u)" 2>/dev/null | wc -l)"
echo "bus variable set: ${DBUS_SESSION_BUS_ADDRESS:+yes}"
echo "root mount: $(awk '$2=="/"{print $4}' /proc/mounts | cut -d, -f1)"
echo "SHELL-OK-$((40+2))"
S
echo "host: XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR entries=$(ls -A "/run/user/$(id -u)" | wc -l) root=$(awk '$2=="/"{print $4}' /proc/mounts | cut -d, -f1)" > "$O/host.txt"
start_server "$O/server.log"   # attempt 1 had no server: the fresh home listed no model
"$BIN" list > "$O/models.txt" 2>&1
rm -f "$R/watch.stop"; python3 "$R/scripts/bwrap_watch.py" "$O/bwrap_watch.json" "$R/watch.stop" & W=$!
cd "$R/shellwork"
timeout 300 "$BIN" agent -m $M -p 'Run this shell command with run_command: sh check.sh ; then report its output lines exactly.' \
  --output-format json --allowed-tools 'run_command(sh check.sh*)' --max-steps 4 > "$O/agent.json" 2> "$O/agent.stderr"
echo "AGENT_EXIT=$?" >> "$O/host.txt"
touch "$R/watch.stop"; wait $W; stop_server
sed -i "s#$HOME#/home/<user>#g; s#$(id -un)#<user>#g" "$O"/*
