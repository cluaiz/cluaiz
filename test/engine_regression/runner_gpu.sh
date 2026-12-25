#!/bin/bash
# The checks of the model process (serving.isolate_models) that need an NVIDIA GPU (Linux).
#   bash test/engine_regression/runner_gpu.sh <debug cluaiz> <release cluaiz> <copy of a home with models> <chat model id> [more arguments of runner_crash.py]
# Both programs need libggml-cuda.so beside them. Uses ports 8121 and 8123 to 8125 on 127.0.0.1 and only the given home.
# The case slow_client needs small socket buffers: see the first lines of runner_crash.py.
set -u
DEBUG=$1 RELEASE=$2 HOME_DIR=$3 MODEL=$4; shift 4
HERE=$(cd "$(dirname "$0")" && pwd)
SETTINGS=$HOME_DIR/config/settings.json
LOG=$HOME_DIR/runner_gpu.log
used() { nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1; }
gpu() { nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader | sed 's/^/      pid /'; echo "      whole card: $(used) MiB"; }
ask() { curl -s -m 300 http://127.0.0.1:8121/v1/chat/completions -H 'content-type: application/json' -d "{\"model\":\"$MODEL\",\"messages\":[{\"role\":\"user\",\"content\":\"${2:-Say hello.}\"}],\"max_tokens\":$1,\"think_mode\":\"off\"}" |
    python3 -c 'import json, sys; d = json.load(sys.stdin); print("      answer:", repr((d["choices"][0]["message"]["content"] if "choices" in d else d))[:200])'; }
start() {
    echo "{\"serving\": {\"isolate_models\": $1}}" > "$SETTINGS"
    CLUAIZ_HOME=$HOME_DIR CLUAIZ_PORT=8121 CLUAIZ_HOST=127.0.0.1 "$RELEASE" serve > "$LOG" 2>&1 &
    SERVER=$!
    until curl -sf http://127.0.0.1:8121/v1/models > /dev/null; do sleep 0.5; done
}
model_process() { pgrep -P $SERVER -f "cluaiz runner"; }

echo "== 1. every crash case with the model on the GPU"
echo '{}' > "$SETTINGS"; before=$(used)
python3 -u "$HERE/runner_crash.py" --exe "$DEBUG" --home "$HOME_DIR" --model "$MODEL" "$@"
sleep 2; echo "      card before $before MiB, after $(used) MiB"

echo "== 2. who holds GPU memory"
for isolate in false true; do
    start $isolate; echo "   isolate_models $isolate: server $SERVER, before a load"; gpu
    ask 16 > /dev/null; echo "   model loaded, model process: $(model_process)"; gpu
    if [ $isolate = true ]; then
        kill -9 $(model_process); begun=$(date +%s%N)
        while pgrep -P $SERVER -f "cluaiz runner" > /dev/null || [ "$(used)" -gt 1000 ]; do [ $(( ($(date +%s%N) - begun) / 1000000 )) -gt 20000 ] && break; done
        echo "   model process killed, $(( ($(date +%s%N) - begun) / 1000000 )) ms later"; gpu
        ask 16; echo "   loaded again"; gpu
    fi
    kill -INT $SERVER; wait $SERVER; sleep 1; echo "   server ended"; gpu
done

echo "== 3. another program takes all free memory of the card: during an answer, and before a load"
hog() { python3 - "$1" <<'P' &
import ctypes, sys, time
cuda = ctypes.CDLL("libcuda.so.1"); cuda.cuInit(0); context = ctypes.c_void_p(); cuda.cuCtxCreate_v2(ctypes.byref(context), 0, 0)
size = 1 << 30
while size > 1 << 20:
    p = ctypes.c_uint64()
    if cuda.cuMemAlloc_v2(ctypes.byref(p), ctypes.c_size_t(size)): size >>= 1
time.sleep(int(sys.argv[1]))
P
HOG=$!; sleep 4; }
start true; ask 16 > /dev/null
hog 60; echo "   card full: $(used) MiB"; ask 300 "Write a long story."
kill -9 $(model_process); hog 60; echo "   model process killed and its memory taken: $(used) MiB"; ask 16
kill $(jobs -p | grep -v "^$SERVER$") 2>/dev/null; sleep 2
echo "   server alive: $(kill -0 $SERVER && echo yes), card free again:"; ask 16; gpu
grep -iE "error|warn|ended|planned" "$LOG" | tail -15 | cut -c1-240
kill -INT $SERVER; wait $SERVER

echo "== 4. speed on the GPU"
echo '{}' > "$SETTINGS"
for slots in 1 4; do
    python3 -u "$HERE/runner_speed.py" --home "$HOME_DIR" --model "$MODEL" --slots $slots --rounds 60 off="$RELEASE":off on="$RELEASE":on
done
