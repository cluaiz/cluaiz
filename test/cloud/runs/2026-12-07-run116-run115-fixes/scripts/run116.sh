#!/usr/bin/env bash
# Run 116 on the CPU VM cluaiz-mu-cpu: end-to-end checks of the four run 115 fixes. Source ~/r116/src (a link to the run 114 worktree, checked out at the fixes; branch
# feat/key-security with the fixes), CPU build `cargo build -p cmd --release --no-default-features`. Isolated
# home ~/r116/home, port 8011. Models: Qwen3-0.6B and Qwen3-1.7B Q4_K_M from run 112's home (linked),
# Qwen3.5-2B-MTP Q4_K_M pulled into ~/r116/home.
# Steps: build | pull | fd | switch | oldswitch | mtp | tools | oldfd (eventfd count of the run 114 build of the branch, before the fixes, kept as ~/r116/old/cluaiz)
set -uo pipefail
R=~/r116; SRC=$R/src; OUT=$R/out; H=$R/home; S=$SRC/test/cloud/runs/2026-12-07-run116-run115-fixes/scripts
BIN=$SRC/target/release/cluaiz; mkdir -p $OUT
Q3=qwen3-0.6b-gguf-Q4_K_M; Q3B=qwen3-1.7b-gguf-Q4_K_M; Q35M=qwen3.5-2b-mtp-gguf-Q4_K_M
source ~/.cargo/env 2>/dev/null
home() {
  mkdir -p $H/config $H/models/chat
  for m in $Q3 $Q3B; do [ -e $H/models/chat/$m ] || ln -s ~/r112/homes/models/models/chat/$m $H/models/chat/$m; done
  # run 112's entries for the two Qwen3 models join the registry (the pull writes its own entry first)
  python3 - $H/config/model_registry.json ~/r112/homes/models/config/model_registry.json <<'PY'
import json, os, sys
mine, theirs = sys.argv[1], json.load(open(sys.argv[2]))
reg = json.load(open(mine)) if os.path.exists(mine) else {"installed_models": {}}
missing = {k: v for k, v in theirs["installed_models"].items() if k not in reg["installed_models"]}
if missing:
    reg["installed_models"].update(missing)
    json.dump(reg, open(mine, "w"), indent=2)
PY
}
settings() { echo "$1" > $H/config/settings.json; }
serve() {  # <log tag> [env] [bin]
  env ${2:-} CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 ${3:-$BIN} serve > $OUT/server_$1.log 2>&1 &
  PID=$!
  for i in $(seq 180); do curl -sf http://127.0.0.1:8011/health > /dev/null && return; sleep 1; done; echo "server did not start"
}
stop() { kill $PID 2>/dev/null; for i in $(seq 20); do kill -0 $PID 2>/dev/null || return; sleep 1; done; kill -9 $PID 2>/dev/null; }
home
case "$1" in
  build)
    cd $SRC && /usr/bin/time -v cargo build -p cmd --release --no-default-features > $OUT/build.log 2>&1; echo "exit $?" >> $OUT/build.log
    tail -3 $OUT/build.log; grep -E "Elapsed|Maximum resident" $OUT/build.log ;;
  pull)
    CLUAIZ_HOME=$H CLUAIZ_NONINTERACTIVE=1 $BIN pull unsloth/Qwen3.5-2B-MTP-GGUF:Q4_K_M > $OUT/pull.out 2>&1; echo "exit $?" >> $OUT/pull.out; tail -3 $OUT/pull.out ;;
  fd)
    settings '{"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":2048}}'; serve fd
    python3 $S/check116.py fd $PID $Q3 500 > $OUT/fd.out 2>&1; stop; tail -1 $OUT/fd.out ;;
  oldfd)
    settings '{"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":2048}}'; serve oldfd "" ~/r116/old/cluaiz
    python3 $S/check116.py fd $PID $Q3 100 > $OUT/oldfd.out 2>&1; stop; tail -1 $OUT/oldfd.out ;;
  switch)
    settings '{"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":1024,"max_queued":256}}'; serve switch
    python3 $S/check116.py switch $H $Q3 $Q3B 50 > $OUT/switch.out 2>&1; stop
    grep -c "could not be read" $OUT/server_switch.log | sed 's/^/registry read warnings: /' >> $OUT/switch.out; tail -2 $OUT/switch.out ;;
  oldswitch)  # the registry is copied before and put back after (the old build may set it aside)
    cp $H/config/model_registry.json $R/registry_before_oldswitch.json
    settings '{"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":1024,"max_queued":256}}'; serve oldswitch "" ~/r116/old/cluaiz
    python3 $S/check116.py switch $H $Q3 $Q3B 50 > $OUT/oldswitch.out 2>&1; stop
    grep -c "could not be read" $OUT/server_oldswitch.log | sed 's/^/registry read warnings: /' >> $OUT/oldswitch.out; tail -2 $OUT/oldswitch.out
    ls $H/config | grep -E "broken|tmp" | sed 's/^/left: /' >> $OUT/oldswitch.out
    mkdir -p $OUT/oldswitch_registry; mv $H/config/model_registry.json.* $OUT/oldswitch_registry/ 2>/dev/null
    cp $H/config/model_registry.json $OUT/oldswitch_registry/after.json; cp $R/registry_before_oldswitch.json $H/config/model_registry.json ;;
  mtp)
    settings '{"embeddings":{"enabled":false},"serving":{"slots":4,"ctx_per_slot":2048}}'; serve mtp CLUAIZ_MTP=on
    python3 $S/check116.py mtp $Q35M 4 > $OUT/mtp.out 2>&1; stop
    echo "server log: $(grep -c '\[Batch\]' $OUT/server_mtp.log) [Batch] lines, $(grep -c '\[MTP\]' $OUT/server_mtp.log) [MTP] lines" >> $OUT/mtp.out; tail -2 $OUT/mtp.out ;;
  tools)
    settings '{"embeddings":{"enabled":false},"serving":{"slots":1,"ctx_per_slot":4096}}'; serve tools
    python3 $S/check116.py tools $Q35M 5 > $OUT/tools.out 2>&1; stop
    grep "NativeTools\] Parsed" $OUT/server_tools.log | sed 's/.*Parsed/Parsed/' | sort | uniq -c >> $OUT/tools.out; tail -4 $OUT/tools.out ;;
esac
echo "STEP_DONE $1 $(date -u +%T)"
