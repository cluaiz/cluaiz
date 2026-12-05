#!/usr/bin/env bash
# Run 107: Engine built from main with the fork synced to upstream llama.cpp b13004, on the L4 VM (cluaiz-32gb).
#   A. regression: run 89's SSD-streaming case (Qwen3-30B-A3B Q4_K_M, 8 GB VRAM free, 12 GB RAM cgroup, page cache
#      dropped, `cluaiz serve` defaults, four prompts + pp512/pp2048, 3 rounds) with run 89's run_case_g.sh
#   B. dense model load (phi-4-mini Q4_K_M)
#   C. Qwen4-35B-A3B: `cluaiz show`, full GPU UD-IQ2_XXS (bench, serve x3 with first token, thinking on/off,
#      tool call, contexts 4k/16k/32k), SSD streaming UD-IQ4_XS (run_case_g.sh, same limits as A), CPU only
# GPU power, utilisation and VRAM are logged once a second for the whole run (power.csv); steps.log has the times.
# Isolated homes under ~/r104/homes*, port 8011; ~/.cluaiz and port 8000 are never used.
set -uo pipefail
R=~/r104; OUT=$R/out; mkdir -p "$OUT"
SRC=$R/src; BIN=$SRC/target/release/cluaiz; PROMPTS=$SRC/cmd/src/cli/data/bench_mtp_prompts.json
KIT=$SRC/test/cloud/remote/ssd_prefetch; CLIENT=$R/client107.py
step() { echo "== $(date -u +%FT%TZ) $*" | tee -a "$OUT/steps.log"; }
drop() { sync; echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null; }
only() { [ -z "${PARTS:-}" ] || [[ " $PARTS " == *" $1 "* ]]; }

{ uname -a; nproc; free -m; nvidia-smi --query-gpu=name,memory.total,driver_version,power.limit --format=csv; df -h /;
  "$BIN" --version; git -C "$SRC" log --oneline -1; git -C "$SRC/engine/llama/llama.cpp" log --oneline -1; } > "$OUT/machine.txt" 2>&1
nvidia-smi --query-gpu=timestamp,power.draw,utilization.gpu,memory.used --format=csv,noheader -lms 1000 >> "$OUT/power.csv" &
PWR=$!
trap 'kill $PWR 2>/dev/null' EXIT

Q2=$R/models/UD-IQ2_XXS; Q4=$R/models/UD-IQ4_XS
F2=$Q2/Qwen4-35B-A3B-UD-IQ2_XXS-00001-of-00002.gguf; F4=$Q4/Qwen4-35B-A3B-UD-IQ4_XS-00001-of-00002.gguf
ID2=qwen4-35b-a3b-gguf-UD-IQ2_XXS; ID4=qwen4-35b-a3b-gguf-UD-IQ4_XS
# A base home per model: run 89's config, this model in the registry, models/chat/<id> linking the files
mkbase() {  # <base dir> <id> <files...>
  local b=$1 id=$2; shift 2
  [ -d "$b" ] && return
  mkdir -p "$b/models/chat/$id"; cp -a ~/r89/base/config "$b/"; rm -f "$b/config/model_registry.json"
  for f in "$@"; do ln -s "$f" "$b/models/chat/$id/"; done
  python3 $R/register.py "$b" "$id" unsloth/Qwen4-35B-A3B-GGUF $(for f in "$@"; do echo "$b/models/chat/$id/$(basename $f)"; done)
}
mkbase $R/base2 $ID2 $F2 $Q2/*00002-of-00002.gguf
mkbase $R/base4 $ID4 $F4 $Q4/*00002-of-00002.gguf
cz() { env -i HOME=$HOME PATH=$PATH USER=$USER CLUAIZ_HOME="$1" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1 "${@:2}"; }

if only show; then
  step "show"
  for f in $F2 $F4; do cz $R/base2 "$BIN" show "$f" > "$OUT/show_$(basename $(dirname $f)).txt" 2>&1; done
  cz $R/base2 "$BIN" list > "$OUT/list_base2.txt" 2>&1
fi

# A: run 89's case with this build (same script, same env as run 89's results/env.sh)
if only regress; then
  step "regression (run 89 case)"
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$BIN PROMPTS=$PROMPTS BASE_HOME=$HOME/r89/base HOMES=$R/homesA \
      ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M CLUAIZ_MODEL_ID=qwen3-30b-a3b-instruct-2507-gguf-Q4_K_M NCMOE=48 \
      CONFIGS="C-auto-serve C-auto" TEXT_PP=512,2048 ROUNDS=3
    bash $KIT/run_case_g.sh $OUT/regress > $OUT/regress.out 2>&1 )
fi

if only dense; then
  step "dense model (phi-4-mini)"
  cz $R/base2 /usr/bin/time -v -o $OUT/dense.time "$BIN" bench $HOME/ch/models/chat/phi-4-mini-instruct-gguf-Q4_K_M/*.gguf -p 512 -n 128 -r 3 -v > $OUT/dense.md 2> $OUT/dense.log
fi

if only full; then
  step "Qwen4 full GPU: bench"
  drop
  cz $R/base2 /usr/bin/time -v -o $OUT/full_bench.time "$BIN" bench "$F2" -p 512,2048 -n 128 -r 3 -v > $OUT/full_bench.md 2> $OUT/full_bench.log
  for c in 4096 16384 32768; do
    step "Qwen4 full GPU: context $c"
    cz $R/base2 "$BIN" bench "$F2" -c $c -p $((c / 2)) -n 128 -r 1 -v > $OUT/full_ctx$c.md 2> $OUT/full_ctx$c.log
  done
  for round in 1 2 3; do
    step "Qwen4 full GPU: serve round $round"
    H=$R/homes2/r$round; [ -d $H ] || { mkdir -p $H; cp -a $R/base2/config $H/; ln -s $R/base2/models $H/models; }
    drop
    cz $H "$BIN" -vv serve > $OUT/full_serve_r$round.server.log 2>&1 &
    SPID=$!
    for _ in $(seq 1 300); do curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break; sleep 1; done
    t0=$(date +%s.%N); python3 $KIT/cep_load.py 8011 $ID2 > $OUT/full_serve_r$round.load.json 2>&1
    echo "load_s $(awk -v a=$t0 -v b=$(date +%s.%N) 'BEGIN{printf "%.1f", b-a}')" > $OUT/full_serve_r$round.load.txt
    python3 $CLIENT 8011 $ID2 $PROMPTS off 512,2048 tools > $OUT/full_serve_r$round.off.jsonl 2> $OUT/full_serve_r$round.off.md
    python3 $CLIENT 8011 $ID2 $PROMPTS on > $OUT/full_serve_r$round.on.jsonl 2> $OUT/full_serve_r$round.on.md
    pkill -TERM -f "cluaiz -vv serve"; wait $SPID
  done
fi

if only ssd; then
  step "Qwen4 SSD streaming (run 89 limits)"
  ( export LLAMA_SRC=$HOME/r89/llama.cpp CLUAIZ=$BIN PROMPTS=$PROMPTS BASE_HOME=$R/base4 HOMES=$R/homes4 \
      ID=$ID4 CLUAIZ_MODEL_ID=$ID4 NCMOE=40 CONFIGS="C-auto-serve C-auto" TEXT_PP=512,2048 ROUNDS=3
    bash $KIT/run_case_g.sh $OUT/ssd > $OUT/ssd.out 2>&1 )
fi

if only cpu; then
  step "Qwen4 CPU only"
  drop
  cz $R/base2 /usr/bin/time -v -o $OUT/cpu.time "$BIN" bench "$F2" --n-gpu-layers 0 -p 512 -n 128 -r 1 -v > $OUT/cpu.md 2> $OUT/cpu.log
fi
step "all done"
