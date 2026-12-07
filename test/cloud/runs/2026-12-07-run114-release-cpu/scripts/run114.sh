#!/usr/bin/env bash
# Run 114 on a CPU VM: the non-GPU release checks for 0.3.0 beta. Isolated homes under ~/r114/homes, port 8011
# (the wave_b journeys refuse 8011 and use 8012). main is built in ~/r112/src, feat/key-security in ~/r114/ks
# (both `cargo build -p cmd --release --no-default-features`, the CPU build).
# Steps: cep | journeys | tools | cli | ops | orgs | embed | ladder <slots> | edge <slots> | soak <slots> <users> <min>
#        | units | keys
set -uo pipefail
R=~/r114; SRC=~/r112/src; OUT=$R/out; HOMES=$R/homes; mkdir -p $OUT $HOMES
S=$SRC/test/cloud/runs/2026-12-07-run114-release-cpu/scripts; [ -d $S ] || S=$R/scripts
RUNS=$SRC/test/cloud/runs
BIN=$SRC/target/release/cluaiz
MH=~/r112/homes/models   # home with qwen3-0.6b and qwen3-1.7b Q4_K_M (pulled in run 112)
M=qwen3-0.6b-gguf-Q4_K_M
source ~/.cargo/env 2>/dev/null; export PATH=$HOME/node22/bin:$HOME/.local/bin:$PATH
fresh() {  # <name> [models] -> $H
  H=$HOMES/$1; rm -rf $H; mkdir -p $H/config
  if [ "${2:-}" = models ]; then ln -s $MH/models $H/models; cp $MH/config/model_registry.json $H/config/; fi
}
settings() { echo "$1" > $H/config/settings.json; }
serve() {  # [bin] [host]
  CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=${2:-127.0.0.1} CLUAIZ_NONINTERACTIVE=1 ${1:-$BIN} serve > $H/server.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && return; sleep 1; done; echo "server did not start"
}
stop() { kill $PID 2>/dev/null; for i in $(seq 20); do kill -0 $PID 2>/dev/null || return; sleep 1; done; kill -9 $PID 2>/dev/null; }
case "$1" in
  cep)
    fresh cep models; settings '{"embeddings":{"enabled":false},"ops":{"metrics_enabled":true}}'; serve
    python3 $S/cep_contract.py $H $SRC/docs/api/cep/openrpc.json > $OUT/cep_contract.out 2>&1; echo "exit $?" >> $OUT/cep_contract.out
    stop; tail -3 $OUT/cep_contract.out ;;
  journeys)
    fresh j1 models; python3 $SRC/test/cep/journeys.py --exe $BIN --home $H --port 8011 > $OUT/cep_journeys.out 2>&1; echo "exit $?" >> $OUT/cep_journeys.out
    fresh j2 models; python3 $SRC/test/cep/mcp_journey.py --exe $BIN --home $H --port 8011 > $OUT/mcp_journey.out 2>&1; echo "exit $?" >> $OUT/mcp_journey.out
    fresh seed models
    for j in fs system models tools; do
      rm -rf $HOMES/wb_$j; python3 $SRC/test/cep/wave_b/${j}_http_journey.py --exe $BIN --seed-home $HOMES/seed --home $HOMES/wb_$j --port 8012 $([ $j = models ] && echo --check-load) > $OUT/wave_b_$j.out 2>&1
      echo "exit $?" >> $OUT/wave_b_$j.out
    done
    tail -n 2 $OUT/cep_journeys.out $OUT/mcp_journey.out $OUT/wave_b_*.out ;;
  tools)
    fresh tools; settings '{"embeddings":{"enabled":false}}'; serve
    PATH=$HOME/.local/bin:$PATH python3 $S/tools_all.py $H > $OUT/tools_all.out 2>&1; cp $H/tools_all.json $OUT/ 2>/dev/null
    stop; tail -1 $OUT/tools_all.out ;;
  cli)
    fresh cli models; settings '{"embeddings":{"enabled":false}}'
    bash $S/cli_all.sh $BIN $H $OUT/cli_all.out ;;
  ops)
    CLUAIZ_BIN=$BIN MODELS_HOME=$MH python3 $RUNS/2026-12-05-run108-ops-auth/scripts/e2e_ops_auth.py > $OUT/ops_auth.out 2>&1; tail -1 $OUT/ops_auth.out ;;
  orgs)
    fresh orgs models; settings '{"embeddings":{"enabled":false}}'; serve
    CLUAIZ_HOME=$H python3 $S/orgs_roles.py $M > $OUT/orgs.out 2>&1; echo "exit $?" >> $OUT/orgs.out
    stop; grep -c ^PASS $OUT/orgs.out; grep ^FAIL $OUT/orgs.out ;;
  embed)
    EH=$R/ehomes; mkdir -p $EH/models
    if [ ! -d $EH/models/models ]; then
      CLUAIZ_HOME=$EH/models CLUAIZ_NONINTERACTIVE=1 $BIN pull CompendiumLabs/bge-small-en-v1.5-gguf < /dev/null > $OUT/embed_pull.out 2>&1
      CLUAIZ_HOME=$EH/models CLUAIZ_NONINTERACTIVE=1 $BIN pull second-state/All-MiniLM-L6-v2-Embedding-GGUF < /dev/null >> $OUT/embed_pull.out 2>&1; echo "exit $?" >> $OUT/embed_pull.out
    fi
    cd $RUNS/2026-12-05-run104-embeddings-vm/scripts
    CLUAIZ_BIN=$BIN RUN_HOMES=$EH CLUAIZ_NONINTERACTIVE=1 python3 e2e_embeddings.py ${BIG:-2000} > $OUT/embeddings.out 2>&1; echo "exit $?" >> $OUT/embeddings.out
    tail -3 $OUT/embeddings.out ;;
  ladder)
    fresh ladder$2 models
    settings "{\"optimization\":{\"n_gpu_layers\":0},\"embeddings\":{\"enabled\":false},\"serving\":{\"slots\":$2,\"ctx_per_slot\":1024,\"max_queued\":500,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}"
    serve; python3 $RUNS/2026-12-06-run112-multi-user/scripts/multi_load.py $M ${LEVELS:-1,4,8,16} ${ROUNDS:-2} 64 > $OUT/ladder_slots$2.out 2>&1
    stop; grep level $OUT/ladder_slots$2.out ;;
  edge)
    fresh edge$2 models
    settings "{\"optimization\":{\"n_gpu_layers\":0},\"embeddings\":{\"enabled\":false},\"serving\":{\"slots\":$2,\"ctx_per_slot\":1024,\"max_queued\":4,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}"
    serve; MODEL2=qwen3-1.7b-gguf-Q4_K_M python3 $RUNS/2026-12-06-run112-multi-user/scripts/edge.py $M $2 4 > $OUT/edge_slots$2.out 2>&1; echo "exit $?" >> $OUT/edge_slots$2.out
    stop; grep -E "^(PASS|FAIL)|exit" $OUT/edge_slots$2.out | cut -c1-200 ;;
  soak)
    fresh soak models
    settings "{\"optimization\":{\"n_gpu_layers\":0},\"embeddings\":{\"enabled\":false},\"serving\":{\"slots\":$2,\"ctx_per_slot\":2048,\"max_queued\":500,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}"
    serve; python3 $RUNS/2026-12-06-run112-multi-user/scripts/soak.py $M $3 $4 $PID > $OUT/soak.out 2>&1
    grep -ciE "panic|error" $H/server.log > $OUT/soak_server_errors.txt; stop; tail -4 $OUT/soak.out ;;
  units)
    cd $SRC
    cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs.out 2>&1; echo "exit $?" >> $OUT/cep_docs.out
    cargo test --release --no-default-features -p cluaiz-security -p cluaiz-cep -p cluaiz-core > $OUT/unit_small.out 2>&1; echo "exit $?" >> $OUT/unit_small.out
    tail -1 $OUT/cep_docs.out $OUT/unit_small.out ;;
  keys)
    KB=$R/ks/target/release/cluaiz; KS=$R/ks/test/cloud/runs/2026-12-07-run113-key-security/scripts
    IP=$(hostname -I | awk '{print $1}')
    fresh keys; settings '{"embeddings":{"enabled":false}}'; serve $KB 0.0.0.0
    python3 $S/keysec.py $H 1 $IP > $OUT/keys_phase1.out 2>&1; stop
    CLUAIZ_HOME=$H $KB token create --name cli > /dev/null 2>&1; echo "token create exit $?" >> $OUT/keys_phase1.out
    serve $KB 0.0.0.0; python3 $S/keysec.py $H 2 $IP > $OUT/keys_phase2.out 2>&1; stop
    { CLUAIZ_HOME=$H $KB token list; echo "exit $?"; CLUAIZ_HOME=$H $KB token show --all | sed -E 's/sk-cluaiz-[A-Za-z0-9]{8,}/<key>/g'; echo "exit $?"
      CLUAIZ_HOME=$H $KB security alerts | head -20; echo "exit $?"; } > $OUT/keys_cli.out 2>&1
    # run 113's own scripts on a fresh home (pass 1)
    fresh keys113; settings '{"embeddings":{"enabled":false}}'; serve $KB
    (cd $KS && python3 live.py $H) > $OUT/keys_live113.out 2>&1; stop
    tail -1 $OUT/keys_phase1.out $OUT/keys_phase2.out; cat $OUT/keys_cli.out | head -30 ;;
esac
echo "STEP_DONE $1"
