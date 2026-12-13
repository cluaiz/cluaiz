#!/usr/bin/env bash
source ~/.cargo/env
export CLUAIZ_HOME="$HOME/r134/home"
BIN="$HOME/r104/src/target/release/cluaiz"
OUT="$HOME/r134/out"
cd "$HOME/r104/src"

echo "== NAMED_LIB_TESTS $(date -u +%T)"
cargo test --release -p cluaiz-api --lib -- test_copy_refuses_divergent_session_even_at_the_same_length --nocapture > "$OUT/named_divergent.log" 2>&1
echo "EXIT_divergent=$?" >> "$OUT/named_divergent.log"
cargo test --release -p cluaiz-runtime --lib -- test_context_reports_stay_with_their_request_after_both_jobs_end --nocapture > "$OUT/named_context.log" 2>&1
echo "EXIT_context=$?" >> "$OUT/named_context.log"

echo "== LIVE_E2E_2 $(date -u +%T)"
sed -i 's/\r$//' "$HOME/r134/scripts/live134.py"
python3 -I "$HOME/r134/scripts/live134.py" > "$OUT/live_e2e.log" 2>&1
echo "EXIT_live_e2e=$?" >> "$OUT/live_e2e.log"

echo "== PULL_GRANITE $(date -u +%T)"
"$BIN" list > "$OUT/cluaiz_list.log" 2>&1 || true
"$BIN" pull granite31-3b-a800m-iq4xs > "$OUT/pull_granite.log" 2>&1 || true
echo "EXIT_pull=$?" >> "$OUT/pull_granite.log"
ls -la "$HOME/r134/home/models/chat" > "$OUT/models_after_pull.txt" 2>&1

if ls "$HOME/r134/home/models/chat/" | grep -qi granite; then
  GRANITE_ID=$(ls "$HOME/r134/home/models/chat/" | grep -i granite | head -n 1)
  echo "== GRANITE_PROBE ($GRANITE_ID) $(date -u +%T)"
  nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader > "$OUT/gpu_before_probe.txt"
  "$BIN" serve --port 8011 > "$OUT/server_granite.log" 2>&1 &
  SPID=$!
  for i in $(seq 1 30); do curl -sf http://127.0.0.1:8011/health >/dev/null && break; sleep 1; done
  python3 -I "$HOME/r104/src/test/engine_regression/granite_tool_history_probe.py" --first qwen3-1.7b-gguf-Q4_K_M --granite "$GRANITE_ID" --runs 3 > "$OUT/granite_probe.out" 2>&1
  echo "EXIT_granite=$?" >> "$OUT/granite_probe.out"
  nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader > "$OUT/gpu_after_probe.txt"
  kill "$SPID" 2>/dev/null || true
  wait "$SPID" 2>/dev/null || true
else
  echo "GRANITE_NOT_FOUND_AFTER_PULL" > "$OUT/granite_probe_status.txt"
fi
echo "== PHASE2_DONE $(date -u +%T)"
