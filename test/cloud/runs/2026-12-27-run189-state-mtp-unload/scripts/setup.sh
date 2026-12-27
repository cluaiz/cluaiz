cd /dev/shm/r189; tar xzf in.tgz; . env.sh
git fetch -q $W/r189.bundle HEAD && git checkout -q --detach FETCH_HEAD; git log --oneline -5; git status --short | head -3
g++ -shared -fPIC -O1 -Iengine/llama/llama.cpp/include -Iengine/llama/llama.cpp/ggml/include -Iengine/llama/llama.cpp/common -Iengine/llama/llama.cpp/vendor $W/run189/scripts/throw_state.cpp -o $W/throw_state.so -ldl 2>&1 | grep -E "error|warning" | head -20
cat > $W/b2.sh <<'E'
. /dev/shm/r189/env.sh; run build-after cargo build $N -p cmd; mkdir -p $W/after; cp -L $CARGO_TARGET_DIR/release/cluaiz $CARGO_TARGET_DIR/release/*.so* $W/after/; touch $W/out/after.done
run test-llama cargo test $N -p llama-engine --no-fail-fast; touch $W/out/llama.done
E
cat > $W/pull.sh <<'E'
cd /dev/shm/r189; export CLUAIZ_HOME=/dev/shm/r189/home CLUAIZ_PORT=8011 CLUAIZ_NONINTERACTIVE=1 NO_COLOR=1
for m in unsloth/Qwen3.5-0.8B-GGUF:Q4_K_M unsloth/Qwen3.5-2B-MTP-GGUF:Q4_K_M; do timeout 900 ./before/cluaiz pull $m < /dev/null; echo "EXIT $m $?"; done; touch out/pull.done
E
setsid nohup bash $W/b2.sh > $W/out/b2.out 2>&1 < /dev/null &
setsid nohup bash /dev/shm/r189/pull.sh > /dev/shm/r189/out/pull.log 2>&1 < /dev/null &
sleep 50; ls -la $W/throw_state.so; tail -c 300 $W/out/pull.log; tail -3 $W/out/build-after.log; df -h /dev/shm | tail -1
