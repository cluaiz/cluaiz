#!/usr/bin/env bash
# Run 107, fourth pass: UD-IQ4_XS full GPU (the planner fits it on the L4 with the n-gram table in RAM)
set -uo pipefail
R=~/r104; OUT=$R/out; SRC=$R/src; BIN=$SRC/target/release/cluaiz; PROMPTS=$SRC/cmd/src/cli/data/bench_mtp_prompts.json
KIT=$SRC/test/cloud/remote/ssd_prefetch; CLIENT=$R/client107.py
step() { echo "== $(date -u +%FT%TZ) $*" | tee -a "$OUT/steps.log"; }
drop() { sync; echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null; }
nvidia-smi --query-gpu=timestamp,power.draw,utilization.gpu,memory.used --format=csv,noheader -lms 1000 >> "$OUT/power.csv" &
PWR=$!; trap 'kill $PWR 2>/dev/null' EXIT
F4=$R/models/UD-IQ4_XS/Qwen4-35B-A3B-UD-IQ4_XS-00001-of-00002.gguf; ID4=qwen4-35b-a3b-gguf-UD-IQ4_XS
cz() { env -i HOME=$HOME PATH=$PATH USER=$USER CLUAIZ_HOME="$1" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 "${@:2}"; }
step "Qwen4 IQ4_XS full GPU: bench (warm page cache after a first load)"
cz $R/base4 "$BIN" bench "$F4" -p 512 -n 8 -r 1 > /dev/null 2>&1
cz $R/base4 /usr/bin/time -v -o $OUT/full4_bench.time "$BIN" bench "$F4" -p 512,2048 -n 128 -r 3 -v > $OUT/full4_bench.md 2> $OUT/full4_bench.log
for round in 1 2 3; do
  step "Qwen4 IQ4_XS full GPU: serve round $round"
  H=$R/homes4f/r$round; [ -d $H ] || { mkdir -p $H; cp -a $R/base4/config $H/; ln -s $R/base4/models $H/models; }
  drop
  cz $H "$BIN" -vv serve > $OUT/full4_serve_r$round.server.log 2>&1 &
  SPID=$!
  for _ in $(seq 1 300); do curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break; sleep 1; done
  t0=$(date +%s.%N); python3 $KIT/cep_load.py 8011 $ID4 > $OUT/full4_serve_r$round.load.json 2>&1
  echo "load_s $(awk -v a=$t0 -v b=$(date +%s.%N) 'BEGIN{printf "%.1f", b-a}')" > $OUT/full4_serve_r$round.load.txt
  python3 $CLIENT 8011 $ID4 $PROMPTS off 512,2048 > $OUT/full4_serve_r$round.off.jsonl 2> $OUT/full4_serve_r$round.off.md
  pkill -TERM -f "cluaiz -vv serve"; wait $SPID
done
step "pass 4 done"
