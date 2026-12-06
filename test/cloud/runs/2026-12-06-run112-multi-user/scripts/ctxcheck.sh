#!/usr/bin/env bash
# Run 112 follow-up: the soak's long prompt on (a) one slot with a 1024-token context, (b) 8 slots of 1024,
# (c) 8 slots of 2048; then a 10-minute soak with 8 slots of 2048. Same home and binary as run112.sh.
set -uo pipefail
R=~/r112; OUT=$R/out2; mkdir -p $OUT; BIN=$R/src/target/release/cluaiz; HOME_M=$R/homes/models; S=$R
M=qwen3-0.6b-gguf-Q4_K_M
cfg() { echo "{\"optimization\":{\"n_gpu_layers\":0$3},\"embeddings\":{\"enabled\":false},\"serving\":{\"slots\":$1,\"ctx_per_slot\":$2,\"max_queued\":500,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}" > $HOME_M/config/settings.json; }
serve() { CLUAIZ_HOME=$HOME_M CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_$1.log 2>&1 & PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done; }
stop() { kill $PID; sleep 3; kill -9 $PID 2>/dev/null; }
cfg 1 0 ',"custom_context_window":1024'; serve one1024; python3 $S/ctxcheck.py $M one_slot_ctx1024 >> $OUT/ctxcheck.out; stop
cfg 8 1024 ''; serve slots8x1024; python3 $S/ctxcheck.py $M slots8_ctx1024 >> $OUT/ctxcheck.out; stop
cfg 8 2048 ''; serve slots8x2048; python3 $S/ctxcheck.py $M slots8_ctx2048 >> $OUT/ctxcheck.out
python3 $R/src/test/cloud/runs/2026-12-06-run112-multi-user/scripts/soak.py $M 16 10 $PID > $OUT/soak2048.out 2>&1; stop
cat $OUT/ctxcheck.out; tail -2 $OUT/soak2048.out; echo CTX_DONE
