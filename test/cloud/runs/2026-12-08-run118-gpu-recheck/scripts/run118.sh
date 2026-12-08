#!/usr/bin/env bash
# Run 118 on the L4 VM cluaiz-32gb: recheck of the run 115 fixes with CUDA. Source ~/r104/src checked out at
# 00fd7680 (branch feat/key-security), `cargo build -p cmd --release`. Isolated home ~/r118/home (config copied
# from ~/r115/home, model folders linked), port 8011. Default open-file limit (1024), never raised.
# Steps: home | build | hwtest | fd | soak <minutes> | switch <n> | ladder <model> <tag> [env] | tools
set -uo pipefail
R=~/r118; OUT=$R/out; S=$R/scripts; H=$R/home; SRC=~/r104/src; BIN=$SRC/target/release/cluaiz
mkdir -p $OUT
Q3=qwen3-0.6b-gguf-Q4_K_M; Q35M=qwen3.5-2b-mtp-gguf-Q4_K_M; Q4=qwen4-35b-a3b-gguf-UD-IQ2_XXS
source ~/.cargo/env 2>/dev/null
settings() {  # <slots> <ctx_per_slot> <max_queued> [embeddings enabled]
  echo "{\"optimization\":{\"n_gpu_layers\":-1},\"embeddings\":{\"enabled\":${4:-false}},\"serving\":{\"slots\":$1,\"ctx_per_slot\":$2,\"max_queued\":$3,\"per_org_max_queued\":0,\"queue_timeout_seconds\":1800}}" > $H/config/settings.json
}
serve() {  # <log tag> [extra env]
  env ${2:-} CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 $BIN serve > $OUT/server_$1.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && break; sleep 1; done
  echo "open-file limit of the Engine: $(grep 'Max open files' /proc/$PID/limits)" >> $OUT/limits.txt
}
stop() { kill $PID; sleep 4; kill -9 $PID 2>/dev/null; wait $PID 2>/dev/null; sleep 2; }
echo "ulimit -n in this shell: $(ulimit -n)" >> $OUT/limits.txt
case "$1" in
  home)
    mkdir -p $H/config $H/models
    cp ~/r115/home/config/model_registry.json $H/config/
    for d in ~/r115/home/models/*; do
      [ -e $H/models/$(basename $d) ] && continue
      if [ "$(basename $d)" = "embedding" ]; then cp -rL $d $H/models/; else cp -rs $d $H/models/; fi
    done
    sed -i "s#/r115/home/#/r118/home/#g" $H/config/model_registry.json
    python3 -c "import json;r=json.load(open('$H/config/model_registry.json'))['installed_models'];[print(k,v.get('local_dir'),[f['name'] for f in v.get('files',[])]) for k,v in r.items()]" ;;
  build)
    cd $SRC && /usr/bin/time -v cargo build -p cmd --release > $OUT/build.log 2>&1; echo "exit $?" >> $OUT/build.log
    tail -3 $OUT/build.log; grep -E "Elapsed|Maximum resident" $OUT/build.log ;;
  hwtest)
    cd $SRC && cargo test --release -p cluaiz-hw live_readings > $OUT/hwtest.out 2>&1; echo "exit $?" >> $OUT/hwtest.out; tail -8 $OUT/hwtest.out ;;
  fd)
    settings 8 2048 1000; serve fd
    python3 $S/check118.py fd $PID $Q3 500 > $OUT/fd.out 2>&1
    grep -c "Too many open files" $OUT/server_fd.log | sed 's/^/Too many open files lines: /' >> $OUT/fd.out; stop; tail -2 $OUT/fd.out ;;
  soak)
    settings 8 4096 1000 true; serve soak
    EMB=$(python3 -c "import json;r=json.load(open('$H/config/model_registry.json'))['installed_models'];print([k for k in r if 'bge' in k][0])")
    ( while kill -0 $PID 2>/dev/null; do echo "$(date -u +%T) fds=$(ls /proc/$PID/fd | wc -l) eventfd=$(ls -l /proc/$PID/fd | grep -c eventfd) threads=$(ls /proc/$PID/task | wc -l)"; sleep 60; done ) > $OUT/soak_fds.txt &
    python3 $S/soak115.py $Q3 $EMB 16 $2 $PID > $OUT/soak.out 2>&1
    echo "panic lines: $(grep -ci panic $OUT/server_soak.log), Too many open files lines: $(grep -c 'Too many open files' $OUT/server_soak.log)" >> $OUT/soak.out
    stop; tail -2 $OUT/soak.out ;;
  switch)
    settings 8 2048 64; serve switch
    cp $H/config/model_registry.json $OUT/registry_before_switch.json
    python3 $S/check118.py switch $H $Q3 $Q4 $2 > $OUT/switch.out 2>&1
    cp $H/config/model_registry.json $OUT/registry_after_switch.json
    echo "server log: $(grep -c 'general.architecture' $OUT/server_switch.log) general.architecture lines, $(grep -c 'could not be read' $OUT/server_switch.log) 'could not be read' lines" >> $OUT/switch.out
    stop; tail -2 $OUT/switch.out ;;
  ladder)  # <model> <tag> [env]: slots 8, users 1/4/8/16, 2 rounds, max_tokens 128
    settings 8 2048 1000; serve ladder_$3 "${4:-}"
    python3 $S/multi_load.py $2 1,4,8,16 2 128 > $OUT/ladder_$3.out 2>&1
    echo "server log: $(grep -c '\[Batch\]' $OUT/server_ladder_$3.log) [Batch] lines, $(grep -c '\[MTP\]' $OUT/server_ladder_$3.log) [MTP] lines" >> $OUT/ladder_$3.out
    stop; grep level $OUT/ladder_$3.out; tail -1 $OUT/ladder_$3.out ;;
  tools)
    settings 4 4096 1000; serve tools
    python3 $S/check118.py tools $Q4 5 > $OUT/tools.out 2>&1
    python3 $S/check118.py tools $Q35M 5 >> $OUT/tools.out 2>&1; stop; grep -E "^(PASS|FAIL)" $OUT/tools.out ;;
esac
echo "STEP_DONE $1 $(date -u +%T)"
