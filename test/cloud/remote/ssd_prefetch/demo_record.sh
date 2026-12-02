#!/usr/bin/env bash
# Run 89: screen recordings for the side-by-side video. The same shape as run_case_g.sh (8 GB VRAM left by
# vram_hog.py, RAM capped at 12 GB by a cgroup, swap off, page cache dropped before every run, 4 threads), one
# server load each, then the first request after the load streamed by stream_view.py and recorded by
# rec_cast.py. llama-server gets the planner's placement and the same MoE cache (its best setting); cluaiz
# serve runs with its defaults. Each take: load, one warm-up request (code prompt, 64 tokens, not recorded), then
# the recorded request (chat prompt, 256 tokens). Order L, C, C, L (two takes each).
# SEQ=1 (run 89, second recording): no warm-up; the serve test itself is recorded: the four prompts of
# fair_client.py in order after one load (stream_seq.py), so the video measures what the tables measure.
#
# Usage on the VM: source env.sh; NCMOE=48 MC_MIB=4545 MC_SHARE=0.8 bash demo_record.sh <out_dir>
set -uo pipefail
OUT="${1:-$HOME/r89/demo}"; mkdir -p "$OUT"
HERE="$(cd "$(dirname "$0")" && pwd)"
SERVER="$LLAMA_SRC/build/bin/llama-server"
GGUF=$(ls "$BASE_HOME/models/chat/$ID"/*.gguf | grep -vi mmproj | head -1)
CAP_MB=12288
THREADS=4
COLS=96; ROWS="${ROWS:-30}"
pick() { python3 -c "import json,sys; print([p for p in json.load(open(sys.argv[1])) if p['name']==sys.argv[2]][0]['text'])" "$PROMPTS" "$1"; }
WARM=$(pick code)    # first request after the load, not recorded: the same warm-up for both servers
PROMPT=$(pick chat)  # the recorded request
SIZE=$(python3 -c "import os,sys; print(f'{os.path.getsize(sys.argv[1])/1e9:.1f}')" "$GGUF")
SETUP="Qwen3-30B-A3B Q4_K_M ($SIZE GB) | NVIDIA L4 with 8 GB VRAM free | RAM capped at 12 GB | 4 threads"
drop() { sync; echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null; }
capped() {
  local unit="$1"; shift
  local envs=()
  while [ "$1" != "--" ]; do envs+=("$1"); shift; done; shift
  sudo systemd-run --scope --quiet --unit="$unit" -p MemoryMax="${CAP_MB}M" -p MemorySwapMax=0 \
    sudo -u "$USER" env -i HOME="$HOME" PATH="$PATH" USER="$USER" CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 \
    CLUAIZ_NONINTERACTIVE=1 CLUAIZ_MTP=off "${envs[@]}" "$@"
}
wait_up() {
  for _ in $(seq 1 1800); do
    curl -sf -m 2 -o /dev/null "http://127.0.0.1:$1/health" && return 0
    kill -0 "$2" 2> /dev/null || return 1
    sleep 1
  done
  return 1
}

python3 "$HERE/vram_hog.py" 0 8 30000 > "$OUT/hog.log" 2>&1 & HOGPID=$!
sleep 20; cat "$OUT/hog.log"

take() {  # take <L|C> <n>
  local kind="$1" n="$2" tag="d${2}_$1" t0 spid
  drop
  t0=$(date +%s.%N)
  if [ "$kind" = L ]; then
    capped "r89-$tag" -- "$SERVER" -m "$GGUF" --host 127.0.0.1 --port 8091 -t "$THREADS" -np 1 -c 16384 -ngl 99 \
      -ncmoe "$NCMOE" -fa auto --moe-cache-mib "$MC_MIB" --moe-cache-cpu-share "$MC_SHARE" > "$OUT/$tag.server.log" 2>&1 &
    spid=$!
    wait_up 8091 "$spid" || { echo "$tag: server did not start"; return 1; }
    echo "$tag load $(awk -v a="$t0" -v b="$(date +%s.%N)" 'BEGIN{printf "%.0f", b - a}') s" | tee -a "$OUT/loads.txt"
    if [ "${SEQ:-0}" = 1 ]; then
      python3 "$HERE/rec_cast.py" "$OUT/$tag.cast" "$COLS" "$ROWS" -- python3 -u "$HERE/stream_seq.py" 8091 \
        "llama.cpp (llama-server $(git -C "$LLAMA_SRC" log -1 --format=%h), MoE cache ${MC_MIB} MiB)" "$SETUP" "$PROMPTS" \
        > /dev/null 2> "$OUT/$tag.stats.json"
    else
      python3 "$HERE/stream_view.py" 8091 warm-up "" "$WARM" 64 > /dev/null 2> "$OUT/$tag.warm.json"
      python3 "$HERE/rec_cast.py" "$OUT/$tag.cast" "$COLS" "$ROWS" -- python3 -u "$HERE/stream_view.py" 8091 \
        "llama.cpp (llama-server $(git -C "$LLAMA_SRC" log -1 --format=%h), MoE cache ${MC_MIB} MiB)" "$SETUP" "$PROMPT" 256 \
        > /dev/null 2> "$OUT/$tag.stats.json"
    fi
    sudo pkill -TERM -x llama-server
  else
    local home="$HOMES/demo-$tag"; [ -d "$home" ] || cp -a "$HOMES/base" "$home"
    capped "r89-$tag" CLUAIZ_HOME="$home" -- "$CLUAIZ" -vv serve > "$OUT/$tag.server.log" 2>&1 &
    spid=$!
    wait_up 8011 "$spid" || { echo "$tag: server did not start"; return 1; }
    # cluaiz serve loads on the first request unless asked: load it first (CEP models.load), as llama-server does at start
    python3 "$HERE/cep_load.py" 8011 "$ID" "$home/session.token" > "$OUT/$tag.load.json" 2>&1 || { echo "$tag: load failed"; cat "$OUT/$tag.load.json"; }
    echo "$tag load $(awk -v a="$t0" -v b="$(date +%s.%N)" 'BEGIN{printf "%.0f", b - a}') s" | tee -a "$OUT/loads.txt"
    if [ "${SEQ:-0}" = 1 ]; then
      python3 "$HERE/rec_cast.py" "$OUT/$tag.cast" "$COLS" "$ROWS" -- python3 -u "$HERE/stream_seq.py" 8011 \
        "Cluaiz Engine $("$CLUAIZ" --version | awk '{print $2}') (cluaiz serve, default settings)" "$SETUP" "$PROMPTS" "$ID" \
        > /dev/null 2> "$OUT/$tag.stats.json"
    else
      python3 "$HERE/stream_view.py" 8011 warm-up "" "$WARM" 64 "$ID" > /dev/null 2> "$OUT/$tag.warm.json"
      python3 "$HERE/rec_cast.py" "$OUT/$tag.cast" "$COLS" "$ROWS" -- python3 -u "$HERE/stream_view.py" 8011 \
        "Cluaiz Engine $("$CLUAIZ" --version | awk '{print $2}') (cluaiz serve, default settings)" "$SETUP" "$PROMPT" 256 "$ID" \
        > /dev/null 2> "$OUT/$tag.stats.json"
    fi
    sudo pkill -TERM -f "cluaiz -vv serve"
  fi
  wait "$spid" 2> /dev/null
  cat "$OUT/$tag.stats.json"
}

for spec in "L 1" "C 1" "C 2" "L 2"; do take $spec; done
kill "$HOGPID" 2> /dev/null; wait "$HOGPID" 2> /dev/null
echo "demo done"
