#!/usr/bin/env bash
# Run 115 on the L4 VM: GPU checks of shared steps (serving.slots) for 0.3.0 beta. Isolated home ~/r115/home,
# port 8011. Source and build: ~/r104/src at local main (cargo build -p cmd --release, CUDA). Scripts of this
# run in ~/r115/scripts, run 112's in the source tree.
# Steps: reg | ladder <model> <tag> <slots> <ctx_per_slot> <levels> <rounds> | ladders <model> <short> <rounds>
# | tools | edge | golden <model> <short> | soak <minutes>
set -uo pipefail
R=~/r115; OUT=$R/out; S=$R/scripts; mkdir -p $OUT
S112=~/r104/src/test/cloud/runs/2026-12-06-run112-multi-user/scripts
BIN=~/r104/src/target/release/cluaiz
H=$R/home
Q3=qwen3-0.6b-gguf-Q4_K_M; Q3B=qwen3-1.7b-gguf-Q4_K_M; Q35=qwen3.5-0.8b-gguf-Q4_K_M; Q35M=qwen3.5-2b-mtp-gguf-Q4_K_M
Q4=qwen4-35b-a3b-gguf-UD-IQ2_XXS
settings() {  # <slots> <ctx_per_slot> <max_queued> [embeddings enabled]
  echo "{\"optimization\":{\"n_gpu_layers\":-1},\"embeddings\":{\"enabled\":${4:-false}},\"serving\":{\"slots\":$1,\"ctx_per_slot\":$2,\"max_queued\":$3,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}" > $H/config/settings.json
}
serve() {  # <log tag> [extra env]
  env ${2:-} CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_$1.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
  ( peak=0; while kill -0 $PID 2>/dev/null; do v=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1); [ "$v" -gt "$peak" ] && { peak=$v; echo $peak > $OUT/vram_peak_$1.txt; }; sleep 1; done ) &
  VPID=$!
}
stop() { kill $PID; sleep 4; kill -9 $PID 2>/dev/null; kill $VPID 2>/dev/null; wait $PID 2>/dev/null; sleep 2; }
case "$1" in
  reg)
    Q2=~/r104/models/UD-IQ2_XXS; mkdir -p $H/models/chat/$Q4
    ln -sf $Q2/*.gguf $H/models/chat/$Q4/
    python3 ~/r104/register.py $H $Q4 unsloth/Qwen4-35B-A3B-GGUF $H/models/chat/$Q4/Qwen4-35B-A3B-UD-IQ2_XXS-00001-of-00002.gguf $H/models/chat/$Q4/Qwen4-35B-A3B-UD-IQ2_XXS-00002-of-00002.gguf ;;
  ladder)
    settings $4 $5 1000; serve ladder_$3 "${LENV:-}"
    python3 $S112/multi_load.py $2 $6 $7 ${MAX:-128} > $OUT/ladder_$3.out 2>&1
    echo "{\"vram_peak_mib\": $(cat $OUT/vram_peak_ladder_$3.txt 2>/dev/null || echo -1)}" >> $OUT/ladder_$3.out
    grep -m3 -iE "n_ctx|offload|layers on|planner" $OUT/server_ladder_$3.log >> $OUT/ladder_$3.plan.txt
    stop; echo "== $3"; grep level $OUT/ladder_$3.out | cut -c1-200; tail -1 $OUT/ladder_$3.out ;;
  ladders)
    for c in 1024 2048 4096; do for s in 1 4 8 16 32; do
      bash $0 ladder $2 $3_s${s}_c$c $s $c 1,2,4,8,16,32,64,100 $4
    done; done ;;
  tools)
    settings 4 4096 1000; serve tools
    python3 $S/tools115.py $OUT/tools.json $Q4 $Q35M $Q35 > $OUT/tools.out 2>&1; stop; cat $OUT/tools.out ;;
  edge)
    settings 8 1024 4; serve edge112
    MODEL2=$Q3B python3 $S112/edge.py $Q3 8 4 > $OUT/edge112.out 2>&1; echo "exit $?" >> $OUT/edge112.out; stop
    settings 8 1024 4; serve edge_retry_drop
    python3 $S/edge115.py retry $Q3 8 4 > $OUT/edge115.out 2>&1
    python3 $S/edge115.py drop $Q3 8 4 >> $OUT/edge115.out 2>&1; stop
    settings 4 4096 64; serve edge_media
    python3 $S/edge115.py media $Q35 4 >> $OUT/edge115.out 2>&1; stop
    settings 4 4096 64; serve edge_mtp CLUAIZ_MTP=on
    python3 $S/edge115.py mtp $Q35M 4 >> $OUT/edge115.out 2>&1; stop
    # model switch to the MoE while small-model users run
    settings 8 2048 64; serve edge_switch_moe
    MODEL2=$Q4 python3 $S112/edge.py $Q3 8 64 > $OUT/edge_switch_moe.out 2>&1; echo "exit $?" >> $OUT/edge_switch_moe.out; stop
    cut -c1-400 $OUT/edge112.out $OUT/edge115.out $OUT/edge_switch_moe.out ;;
  golden)
    for cfg in "1 seq" "8 seq" "8 par" "1 seq2"; do set -- $1 $2 $3 $cfg; s=$4; m=$5
      settings $s 2048 64; serve golden_$3_s${s}_$m "${LENV:-}"
      python3 $S/golden115.py $OUT/golden_$3_s${s}_$m.json $2 ${m%2} >> $OUT/golden.out 2>&1; stop
    done
    for b in s1_seq2 s8_seq s8_par; do echo "== $3 s1_seq vs $b" >> $OUT/golden.out; python3 $S/golden115.py cmp $OUT/golden_$3_s1_seq.json $OUT/golden_$3_$b.json >> $OUT/golden.out; done
    grep -A0 "==\|SAME" $OUT/golden.out ;;
  switch)  # load the small model, then ask the split MoE model alone (no other request running)
    settings ${2:-8} 2048 64; serve switch_s${2:-8}
    for m in $Q3 $Q4; do curl -s -m 600 http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json'       -d "{\"model\":\"$m\",\"max_tokens\":8,\"think_mode\":\"off\",\"messages\":[{\"role\":\"user\",\"content\":\"Name a planet.\"}]}" | cut -c1-400 >> $OUT/switch_s${2:-8}.out; echo >> $OUT/switch_s${2:-8}.out; done
    grep -iE "architecture|load" $OUT/server_switch_s${2:-8}.log | tail -8 >> $OUT/switch_s${2:-8}.out; stop; cat $OUT/switch_s${2:-8}.out ;;
  edgefix)
    settings 8 1024 4; serve edge_drop2
    python3 $S/edge115.py drop $Q3 8 4 > $OUT/edge115_drop2.out 2>&1; stop
    settings 4 4096 64; serve edge_media2
    python3 $S/edge115.py media $Q35 4 > $OUT/edge115_media2.out 2>&1; stop; cat $OUT/edge115_drop2.out $OUT/edge115_media2.out | cut -c1-600 ;;
  switchmoe)  # edge.py again with the MoE as the second model; registry restored from its good copy first (arg 1: run tag)
    cp ~/r115/out/registry_evidence/model_registry.json.broken-1796631510 $H/config/model_registry.json
    settings 8 2048 64; serve edge_switch_moe_$2
    MODEL2=$Q4 python3 $S112/edge.py $Q3 8 64 > $OUT/edge_switch_moe_$2.out 2>&1; echo "exit $?" >> $OUT/edge_switch_moe_$2.out; stop
    grep -c "could not be read" $OUT/server_edge_switch_moe_$2.log >> $OUT/edge_switch_moe_$2.out; ls $H/config >> $OUT/edge_switch_moe_$2.out
    cp ~/r115/out/registry_evidence/model_registry.json.broken-1796631510 $H/config/model_registry.json
    cut -c1-300 $OUT/edge_switch_moe_$2.out ;;
  soak)
    settings 8 4096 1000 true; serve soak
    EMB=$(python3 -c "import json;r=json.load(open('$H/config/model_registry.json'))['installed_models'];print([k for k in r if 'bge' in k][0])")
    T=${3:-soak}; [ $T != soak ] && { stop; serve $T; }
    ( while kill -0 $PID 2>/dev/null; do echo "$(date -u +%T) fds=$(ls /proc/$PID/fd | wc -l) eventfd=$(ls -l /proc/$PID/fd | grep -c eventfd) threads=$(ls /proc/$PID/task | wc -l)"; sleep 60; done ) > $OUT/${T}_fds.txt &
    python3 $S/soak115.py $Q3 $EMB 16 $2 $PID > $OUT/$T.out 2>&1
    grep -ciE "panic" $OUT/server_$T.log > $OUT/${T}_panics.txt; stop; tail -3 $OUT/$T.out ;;
  fd2)  # which request kind leaves eventfds open (8 slots)
    settings 8 4096 1000; serve fd2
    python3 $S/fd115.py $Q3 $PID > $OUT/fd2.out 2>&1; stop; cat $OUT/fd2.out ;;
  fd3)  # which request field leaves an eventfd open (slots arg)
    settings ${2:-8} 4096 1000; serve fd3_s${2:-8}
    python3 $S/fd3.py $Q3 $PID > $OUT/fd3_s${2:-8}.out 2>&1; stop; cat $OUT/fd3_s${2:-8}.out ;;
  fd4)  # is the open eventfd tied to the HTTP client
    settings 8 4096 1000; serve fd4
    bash $S/fd4.sh $Q3 $PID > $OUT/fd4.out 2>&1; stop; cat $OUT/fd4.out ;;
  fdrepro)  # eventfds after N embedding requests, then after N chat requests, on a fresh server
    settings 8 4096 1000 true; serve fdrepro
    EMB=$(python3 -c "import json;r=json.load(open('$H/config/model_registry.json'))['installed_models'];print([k for k in r if 'bge' in k][0])")
    fds() { echo "$1 fds=$(ls /proc/$PID/fd | wc -l) eventfd=$(ls -l /proc/$PID/fd | grep -c eventfd)" >> $OUT/fdrepro.out; }
    fds start
    for n in 100 400 500 1000 2000; do for i in $(seq $n); do curl -s -o /dev/null http://127.0.0.1:8011/v1/embeddings -H 'Content-Type: application/json' -d "{\"model\":\"$EMB\",\"input\":\"sentence $i\"}"; done; fds "after +$n embeddings (sequential)"; done
    for i in $(seq 200); do curl -s -o /dev/null http://127.0.0.1:8011/v1/chat/completions -H 'Content-Type: application/json' -d "{\"model\":\"$Q3\",\"max_tokens\":4,\"think_mode\":\"off\",\"messages\":[{\"role\":\"user\",\"content\":\"hi $i\"}]}"; done; fds "after +200 chat"
    for i in $(seq 8); do ( for j in $(seq 250); do curl -s -o /dev/null http://127.0.0.1:8011/v1/embeddings -H 'Content-Type: application/json' -d "{\"model\":\"$EMB\",\"input\":\"p $i $j\"}"; done ) & done; wait; fds "after +2000 embeddings (8 parallel clients)"
    stop; cat $OUT/fdrepro.out ;;
esac
echo "STEP_DONE $1 $(date -u +%T)"
