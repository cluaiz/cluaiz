#!/usr/bin/env bash
# Run 87, after release_tests.sh: Automation end to end with the installed binary against the same
# isolated server (CLUAIZ_HOME=~/ch, port 8011): validate, save, run and read back a two-step flow
# (set + ask on the installed chat model). Output to ~/results/flows.log.
set -u
BIN="$HOME/.cluaiz/bin/cluaiz"
export CLUAIZ_HOME="$HOME/ch" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1
OUT="$HOME/results/flows.log"
"$BIN" serve > "$HOME/results/server_flows.log" 2>&1 &
SERVER=$!
for i in $(seq 1 120); do curl -s -m 2 http://127.0.0.1:8011/health >/dev/null && break; sleep 1; done
cat > "$HOME/hello.flow.yaml" <<'YAML'
flow: cluaiz.flow/1
name: run87-hello
on: [{ manual: {} }]
steps:
  - id: topic
    set: { text: "GPU memory" }
  - id: answer
    ask: "Explain the topic in one short sentence."
    with: { topic: "${{ steps.topic.output.text }}" }
YAML
{
  echo "== validate"; "$BIN" flow validate "$HOME/hello.flow.yaml"; echo "exit $?"
  echo "== save"; yes | "$BIN" flow save "$HOME/hello.flow.yaml"; echo "exit $?"
  echo "== list"; "$BIN" flow list; echo "exit $?"
  echo "== run"; start=$(date +%s); timeout 600 "$BIN" flow run run87-hello; echo "exit $? $(( $(date +%s) - start ))s"
  echo "== logs"; "$BIN" flow logs run87-hello; echo "exit $?"
} > "$OUT" 2>&1
kill "$SERVER" 2>/dev/null
echo "== flows done"
