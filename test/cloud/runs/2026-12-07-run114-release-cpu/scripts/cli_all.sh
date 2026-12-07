#!/usr/bin/env bash
# Run 114: every CLI command and subcommand of `cluaiz help all` on an isolated home (port 8011).
# Each line: exit code, expected (0 = must succeed, E = must fail with a message, H = help only), command.
# `self update` / `self uninstall` and `pull` (tested in other steps) are only shown with -h.
# Usage: cli_all.sh <cluaiz binary> <home with qwen3-0.6b> <out file>
BIN=$1; H=$2; OUT=$3; M=qwen3-0.6b-gguf-Q4_K_M
export CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1
: > $OUT; PASS=0; FAIL=0
W=$H/cliwork; mkdir -p $W; cd $W
t() {  # <expect 0|E> <command...>
  exp=$1; shift
  out=$(timeout 300 "$BIN" "$@" < /dev/null 2>&1); rc=$?
  if [ "$exp" = 0 ] && [ $rc = 0 ]; then ok=PASS; elif [ "$exp" = E ] && [ $rc != 0 ] && [ -n "$out" ] && [ $rc != 124 ] && [ $rc -lt 128 ]; then ok=PASS; else ok=FAIL; fi
  [ $ok = PASS ] && PASS=$((PASS+1)) || FAIL=$((FAIL+1))
  echo "$ok rc=$rc exp=$exp cluaiz $* :: $(echo "$out" | tr '\n' ' ' | cut -c1-220)" >> $OUT
}
# Help of every command and subcommand
"$BIN" help all > $W/help_all.txt 2>&1
grep -oE '^ +cluaiz [a-z][a-z-]*( [a-z][a-z-]*)*' $W/help_all.txt | sed 's/^ *cluaiz //' | sort -u > $W/commands.txt
while read -r c; do t 0 $c -h; done < $W/commands.txt
t 0 -V; t 0 -v
# Without a server
t 0 list; t 0 ls; t 0 show $M; t E show no-such-model; t E rm no-such-model
t 0 status; t 0 calibrate; t 0 config list; t 0 config get optimization.n_gpu_layers; t 0 config path
t 0 config set optimization.n_gpu_layers 0; t 0 config get optimization.n_gpu_layers; t 0 config reset optimization.n_gpu_layers
t E config set no.such.key 1
t 0 permission; t 0 permission telemetry off; t 0 permission lazy-load on; t E permission os-sandbox nonsense
t 0 model set-chat $M
t 0 provider add run114p --url http://127.0.0.1:9/v1; t 0 provider list; t E provider test run114p; t 0 provider remove run114p
t 0 token list; t 0 token show
t 0 skill list; t 0 plugin list; t 0 mcp list; t 0 skill cache ls
t 0 plugin install math; t 0 plugin list; t 0 plugin permission math; t 0 plugin config math; t 0 plugin remove math
t 0 mcp add run114-remote --url http://127.0.0.1:9/mcp; t 0 mcp list; t 0 mcp remove run114-remote
t 0 run $M -n 16 "Reply with the word ok."
t 0 bench $M
printf 'automation: cluaiz.automation/1
name: run114
steps:
  - id: a
    call: system.info
' > $W/auto.yaml
# With a server
"$BIN" serve > $H/cli_server.log 2>&1 & SP=$!
for i in $(seq 120); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
t 0 ps; t 0 storage temp-status; t 0 storage temp-clean
echo "Leave is twenty days a year. Deploys go to port 8011." > $W/doc.txt
t 0 ingest $W/doc.txt
t 0 automation nodes; t 0 automation validate $W/auto.yaml; t 0 automation list
out=$(echo y | timeout 120 "$BIN" automation save $W/auto.yaml 2>&1); rc=$?
[ $rc = 0 ] && { echo "PASS rc=0 cluaiz automation save (y on stdin) :: $(echo $out | cut -c1-200)" >> $OUT; PASS=$((PASS+1)); } || { echo "FAIL rc=$rc cluaiz automation save (y on stdin) :: $(echo $out | cut -c1-300)" >> $OUT; FAIL=$((FAIL+1)); }
t 0 automation run run114; t 0 automation logs run114
t 0 automation disable run114; t 0 automation enable run114; t 0 automation remove run114
t 0 agent -m $M -n 200 --max-steps 4 --yes "List the files in this folder and stop."
echo '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}' | timeout 30 "$BIN" mcp-server > $W/mcp_stdio.txt 2>&1
grep -q '"result"' $W/mcp_stdio.txt && { echo "PASS mcp-server stdio initialize" >> $OUT; PASS=$((PASS+1)); } || { echo "FAIL mcp-server stdio initialize :: $(head -c 300 $W/mcp_stdio.txt)" >> $OUT; FAIL=$((FAIL+1)); }
t E restore /nonexistent.zip
t E model set-chat no-such-model
kill $SP; sleep 3
echo "RESULT $PASS passed, $FAIL failed" >> $OUT
tail -1 $OUT
