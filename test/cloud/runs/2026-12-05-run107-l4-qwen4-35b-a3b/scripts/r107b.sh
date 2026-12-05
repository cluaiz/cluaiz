#!/usr/bin/env bash
# Run 107, second pass: the parts the first pass could not run (vram_hog.py path) and checks its results asked for
#   ctx     pp512 + tg128 at 4k/8k/16k/32k context (first pass: prompt speed fell with the context size)
#   tool3   the same tool request on Qwen3-30B-A3B (full GPU), to see whether the Qwen4 tool-call parse is model-specific
#   mtpoff  one Qwen4 full-GPU serve round with CLUAIZ_MTP=off (the first pass ran with the default, MTP on)
#   regress run 89's case with this build; ssd  Qwen4 UD-IQ4_XS with run 89's limits
set -uo pipefail
R=~/r104; OUT=$R/out; SRC=$R/src; BIN=$SRC/target/release/cluaiz; PROMPTS=$SRC/cmd/src/cli/data/bench_mtp_prompts.json
KIT=$SRC/test/cloud/remote/ssd_prefetch; CLIENT=$R/client107.py; export HOG=$SRC/test/cloud/remote/vram_hog.py
step() { echo "== $(date -u +%FT%TZ) $*" | tee -a "$OUT/steps.log"; }
drop() { sync; echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null; }
only() { [ -z "${PARTS:-}" ] || [[ " $PARTS " == *" $1 "* ]]; }
nvidia-smi --query-gpu=timestamp,power.draw,utilization.gpu,memory.used --format=csv,noheader -lms 1000 >> "$OUT/power.csv" &
PWR=$!; trap 'kill $PWR 2>/dev/null' EXIT
F2=$R/models/UD-IQ2_XXS/Qwen4-35B-A3B-UD-IQ2_XXS-00001-of-00002.gguf
ID2=qwen4-35b-a3b-gguf-UD-IQ2_XXS; ID4=qwen4-35b-a3b-gguf-UD-IQ4_XS; ID3=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M
cz() { env -i HOME=$HOME PATH=$PATH USER=$USER CLUAIZ_HOME="$1" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 "${@:2}"; }
# serve_round <tag> <home base> <model id> <client think> <client pp> <client extra> [env...]
serve_round() {
  local tag=$1 base=$2 id=$3 think=$4 pp=$5 extra=$6; shift 6
  local H=$R/homesB/$tag; [ -d $H ] || { mkdir -p $H; cp -a $base/config $H/; ln -s $base/models $H/models; }
  drop
  cz $H "$@" "$BIN" -vv serve > $OUT/$tag.server.log 2>&1 &
  local spid=$!
  for _ in $(seq 1 300); do curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break; sleep 1; done
  local t0=$(date +%s.%N); python3 $KIT/cep_load.py 8011 $id > $OUT/$tag.load.json 2>&1
  echo "load_s $(awk -v a=$t0 -v b=$(date +%s.%N) 'BEGIN{printf "%.1f", b-a}')" > $OUT/$tag.load.txt
  python3 $CLIENT 8011 $id $PROMPTS $think "$pp" $extra > $OUT/$tag.jsonl 2> $OUT/$tag.md
  pkill -TERM -f "cluaiz -vv serve"; wait $spid
}

if only ctx; then
  for c in 4096 8192 16384 32768; do
    step "Qwen4 full GPU: pp512 at context $c"
    cz $R/base2 "$BIN" bench "$F2" -c $c -p 512 -n 128 -r 3 -v > $OUT/sweep_ctx$c.md 2> $OUT/sweep_ctx$c.log
  done
fi
if only tool3; then
  step "Qwen3-30B tool call (full GPU)"
  echo '[]' > $R/empty_prompts.json
  ( PROMPTS=$R/empty_prompts.json; serve_round tool3 $HOME/r89/base $ID3 off "" tools )
fi
if only mtpoff; then
  step "Qwen4 full GPU serve, MTP off"
  serve_round mtpoff $R/base2 $ID2 off 512,2048 "" CLUAIZ_MTP=off
fi
if only regress; then
  step "regression (run 89 case)"
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$BIN PROMPTS=$PROMPTS BASE_HOME=$HOME/r89/base HOMES=$R/homesA2 \
      ID=$ID3 CLUAIZ_MODEL_ID=$ID3 NCMOE=48 CONFIGS="C-auto-serve C-auto" TEXT_PP=512,2048 ROUNDS=3
    bash $KIT/run_case_g.sh $OUT/regress2 > $OUT/regress2.out 2>&1 )
fi
if only ssd; then
  step "Qwen4 SSD streaming (run 89 limits)"
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$BIN PROMPTS=$PROMPTS BASE_HOME=$R/base4 HOMES=$R/homes4b \
      ID=$ID4 CLUAIZ_MODEL_ID=$ID4 NCMOE=40 CONFIGS="C-auto-serve C-auto" TEXT_PP=512,2048 ROUNDS=3
    bash $KIT/run_case_g.sh $OUT/ssd2 > $OUT/ssd2.out 2>&1 )
fi
step "pass 2 done"
