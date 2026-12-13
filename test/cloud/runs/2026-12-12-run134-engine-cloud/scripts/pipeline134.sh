#!/usr/bin/env bash
# Run 134: Release build, Rust crate tests, named regressions, live E2E + storage + Granite/Qwen probe.
set -uo pipefail
R=~/r134; OUT=$R/out; S=$R/scripts; H=$R/home; SRC=~/r104/src; BIN=$SRC/target/release/cluaiz
mkdir -p $OUT $H/config $H/models
source ~/.cargo/env 2>/dev/null || true

echo "== BUILD $(date -u +%T)"
cd $SRC
/usr/bin/time -v cargo build -p cmd --release > $OUT/build.log 2>&1
BUILD_RC=$?
echo "BUILD_EXIT=$BUILD_RC" | tee -a $OUT/build.log
if [ $BUILD_RC -eq 0 ] && [ -x $BIN ]; then
  sha256sum $BIN > $OUT/binary_sha256.txt
else
  echo "BUILD_FAILED" > $OUT/binary_sha256.txt
fi

echo "== CRATE_TESTS $(date -u +%T)"
for pkg in cluaiz-agents cluaiz-api cluaiz-runtime cluaiz-automation-host; do
  echo "--- $pkg $(date -u +%T) ---"
  /usr/bin/time -v cargo test --release -p $pkg > $OUT/test_${pkg}.log 2>&1
  echo "EXIT_${pkg}=$?" >> $OUT/test_summary.txt
  grep -E "^test result:" $OUT/test_${pkg}.log >> $OUT/test_summary.txt || echo "NO_RESULT_${pkg}" >> $OUT/test_summary.txt
done

echo "== NAMED_REGRESSIONS $(date -u +%T)"
{
  for spec in \
    "cluaiz-agents:linked_project_facts_copy_with_their_native_location" \
    "cluaiz-agents:whole_store_copy_moves_native_notes_to_databases_and_back" \
    "cluaiz-agents:test_flush_reports_a_pending_session_without_an_id" \
    "cluaiz-agents:test_copy_refuses_divergent_session_even_at_the_same_length" \
    "cluaiz-automation-host:automation_files_and_settings_across_homes" \
    "cluaiz-api:test_tool_continuation_sends_only_the_remaining_explicit_budget" \
    "cluaiz-api:test_context_reports_stay_with_their_request_after_both_jobs_end"; do
    pkg="${spec%%:*}"; fn="${spec#*:}"
    echo "=== $pkg :: $fn ==="
    cargo test --release -p "$pkg" -- "$fn" --nocapture
    echo "EXIT_${fn}=$?"
  done
} > $OUT/named_regressions.log 2>&1

if [ $BUILD_RC -ne 0 ] || [ ! -x $BIN ]; then
  echo "SKIP_LIVE_DUE_TO_BUILD_FAIL"
  echo "PIPELINE_DONE $(date -u +%T)"
  exit 1
fi

echo "== SETUP_HOME $(date -u +%T)"
if [ ! -f $H/config/model_registry.json ] && [ -f ~/r118/home/config/model_registry.json ]; then
  cp ~/r118/home/config/model_registry.json $H/config/
  for d in ~/r118/home/models/*; do
    [ -e "$H/models/$(basename "$d")" ] && continue
    if [ "$(basename "$d")" = "embedding" ]; then cp -rL "$d" "$H/models/"; else cp -rs "$d" "$H/models/"; fi
  done
  sed -i "s#/r118/home/#/r134/home/#g" $H/config/model_registry.json
fi
echo '{"optimization":{"n_gpu_layers":-1},"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":2048,"max_queued":64,"per_org_max_queued":0,"queue_timeout_seconds":600}}' > $H/config/settings.json

echo "== LIVE_E2E $(date -u +%T)"
python3 $S/live134.py $H $BIN $OUT > $OUT/live_e2e.log 2>&1
echo "LIVE_E2E_EXIT=$?" >> $OUT/test_summary.txt

echo "== GRANITE_PROBE $(date -u +%T)"
CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_granite.log 2>&1 &
GPID=$!
for i in $(seq 120); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader > $OUT/gpu_before_probe.txt 2>&1 || true
CLUAIZ_HOME=$H python3 -I $SRC/test/engine_regression/granite_tool_history_probe.py --runs 3 > $OUT/granite_probe.out 2>&1
echo "GRANITE_PROBE_EXIT=$?" >> $OUT/test_summary.txt
nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader > $OUT/gpu_after_probe.txt 2>&1 || true
kill $GPID 2>/dev/null; sleep 3; kill -9 $GPID 2>/dev/null; wait $GPID 2>/dev/null || true

echo "PIPELINE_DONE $(date -u +%T)"
