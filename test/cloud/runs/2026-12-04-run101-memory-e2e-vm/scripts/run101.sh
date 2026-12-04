#!/usr/bin/env bash
# Run 101: memory end to end through the Engine on a CPU VM. Isolated CLUAIZ_HOME, port 8011.
# Usage: run101.sh <step>   steps: pull chat long users modes failure
set -x
BIN=~/cluaiz/target/release/cluaiz; S=~/s; OUT=~/out; mkdir -p $OUT
export CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 CEP_PORT=8011 MODEL=${MODEL:-qwen3-4b-gguf-Q4_K_M}
home() { export CLUAIZ_HOME=$1; mkdir -p $CLUAIZ_HOME/config; [ -e $CLUAIZ_HOME/models ] || ln -s ~/models_home/models $CLUAIZ_HOME/models; cp -n ~/models_home/config/*.json $CLUAIZ_HOME/config/; }
start() { $BIN serve >> $OUT/server_$1.log 2>&1 & echo $! > ~/engine.pid; for i in $(seq 120); do curl -sf http://127.0.0.1:8011/health >/dev/null && return; sleep 1; done; echo "engine did not start"; }
stop() { kill $(cat ~/engine.pid) 2>/dev/null; sleep 3; kill -9 $(cat ~/engine.pid) 2>/dev/null; true; }
storage() { mkdir -p $CLUAIZ_HOME/config; echo "$1" > $CLUAIZ_HOME/config/storage.json; }
case "$1" in
  pull) export CLUAIZ_HOME=~/models_home; mkdir -p $CLUAIZ_HOME; $BIN pull unsloth/Qwen3-4B-GGUF:Q4_K_M < /dev/null > $OUT/pull.log 2>&1; echo "exit $?" >> $OUT/pull.log; $BIN list >> $OUT/pull.log 2>&1 ;;
  chat) home ~/h_chat; start chat; python3 $S/e2e_chat_agents.py > $OUT/t2_chat_agents.out 2>&1; stop ;;
  long) home ~/h_long; start long; N=${N:-9000} PHASE=fill python3 $S/e2e_long.py > $OUT/t3_long.out 2>&1; stop; start long2; PHASE=after_restart python3 $S/e2e_long.py >> $OUT/t3_long.out 2>&1; stop ;;
  users) home ~/h_users; start users; PHASE=setup python3 $S/e2e_users.py > $OUT/t4_users.out 2>&1; stop; sleep 2; start users2; sleep 5; PHASE=after_restart python3 $S/e2e_users.py >> $OUT/t4_users.out 2>&1; stop ;;
  modes)
    PG='"pg": { "kind": "sql", "url": "postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_e2e" }'
    MG='"mg": { "kind": "document", "url": "mongodb://127.0.0.1:27017", "database": "cluaiz_e2e" }'
    for mode in mirror remote remote_cache mongo; do
      PGPASSWORD=cluaiz psql -h 127.0.0.1 -U cluaiz -d cluaiz_e2e -c "DROP TABLE IF EXISTS cluaiz_events, cluaiz_sessions, cluaiz_blobs, cluaiz_records CASCADE" >/dev/null 2>&1
      mongosh --quiet mongodb://127.0.0.1/cluaiz_e2e --eval 'db.dropDatabase()' >/dev/null 2>&1
      rm -rf ~/h_mode_$mode; home ~/h_mode_$mode
      case $mode in
        mirror) storage "{ \"stores\": { $PG }, \"default\": { \"primary\": \"files\", \"replicas\": [\"pg\"] } }" ;;
        remote) storage "{ \"stores\": { $PG }, \"default\": { \"primary\": \"pg\" } }" ;;
        remote_cache) storage "{ \"stores\": { $PG }, \"default\": { \"primary\": \"pg\", \"local_cache\": true, \"cache_idle_seconds\": 4 } }" ;;
        mongo) storage "{ \"stores\": { $MG }, \"default\": { \"primary\": \"mg\" } }" ;;
      esac
      start mode_$mode; MODE=$mode python3 $S/e2e_modes.py > $OUT/t5_mode_$mode.out 2>&1; stop
    done ;;
  pages) home ~/h_long; start pages; PHASE=pages python3 $S/e2e_long.py > $OUT/t3_pages_rerun.out 2>&1; stop ;;
  ids) home ~/h_ids; start ids; python3 $S/e2e_session_ids.py > $OUT/ids_sessions_create.out 2>&1; stop ;;
  failure)
    home ~/h_fail; start fail
    PHASE=writer timeout 120 python3 $S/e2e_failure.py > $OUT/t6_crash_writer.out 2>&1 &
    sleep 6; kill -9 $(cat ~/engine.pid); wait
    F=$CLUAIZ_HOME/memory/sessions/s_crash/events.jsonl
    echo "last bytes of the log after kill -9:" > $OUT/t6_crash.out; tail -c 120 $F | od -c | tail -n 3 >> $OUT/t6_crash.out
    if [ "$(tail -c 1 $F | od -An -c | tr -d ' ')" = '\n' ]; then echo "kill -9 left whole lines; a cut line is written by hand to stand for a crash mid-line" >> $OUT/t6_crash.out; printf '{"v":1,"id":"cut","session":"s_crash","seq":' >> $F; fi
    start fail2; PHASE=after_crash python3 $S/e2e_failure.py >> $OUT/t6_crash.out 2>&1
    sudo mkdir -p /mnt/tiny && sudo mount -t tmpfs -o size=3m tmpfs /mnt/tiny && sudo chown $USER /mnt/tiny
    mkdir -p $CLUAIZ_HOME/memory/sessions; ln -sfn /mnt/tiny $CLUAIZ_HOME/memory/sessions/s_full
    PHASE=diskfull python3 $S/e2e_failure.py > $OUT/t6_diskfull.out 2>&1
    rm $CLUAIZ_HOME/memory/sessions/s_full; sudo umount /mnt/tiny
    PHASE=kv python3 $S/e2e_failure.py > $OUT/t6_kv.out 2>&1
    stop
    home ~/h_chat; start fail3; PHASE=delete python3 $S/e2e_failure.py > $OUT/t6_delete.out 2>&1; stop ;;
esac
