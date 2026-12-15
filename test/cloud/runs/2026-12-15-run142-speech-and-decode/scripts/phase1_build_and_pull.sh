#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:/usr/local/cuda/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r142"
RES="$R/results"
SCR="$R/scripts"
mkdir -p "$RES" "$RES/ab" "$RES/tts_test_out" "$RES/audio8_out" "$SCR"

{
  echo "DATE=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  uname -a
  grep -E '^(PRETTY_NAME|VERSION_ID|VERSION)=' /etc/os-release
  nvidia-smi
  free -h
  df -h /
  nproc
  echo "cmake: $(cmake --version | head -n1)"
  echo "cargo: $(cargo --version)"
  echo "soxi: $(soxi --version 2>&1 || true)"
} > "$RES/machine.txt" 2>&1

echo "== 1. CLONE cluaiz/cluaiz @ 61929a2b ==" | tee "$RES/pipeline.log"
rm -rf "$R/src"
git clone --recurse-submodules https://github.com/cluaiz/cluaiz.git "$R/src" > "$RES/git_clone.log" 2>&1
cd "$R/src"
git checkout 61929a2b >> "$RES/git_clone.log" 2>&1
git submodule update --init --recursive >> "$RES/git_clone.log" 2>&1

{
  echo "HEAD=$(git rev-parse HEAD)"
  echo "ENGINE_LLAMA_DIR=$(git -C engine/llama rev-parse HEAD)"
  echo "SUBMODULE_LLAMA_CPP=$(git -C engine/llama/llama.cpp rev-parse HEAD)"
  git submodule status
} > "$RES/commit.txt" 2>&1
cat "$RES/commit.txt" >> "$RES/pipeline.log"

echo "== 2. BUILD ENGINE (CUDA RELEASE) ==" | tee -a "$RES/pipeline.log"
cd "$R/src"
cargo build -p cmd --release > "$RES/build.log" 2>&1
EC_BUILD=$?
echo "EXIT_build=$EC_BUILD" > "$RES/exit_codes.txt"
sha256sum "$R/src/target/release/cluaiz" > "$RES/bin_sha256.txt" 2>&1 || true
echo "BUILD_EXIT=$EC_BUILD" | tee -a "$RES/pipeline.log"

echo "== 3. BUILD llama-server AT a2d0fbed AND 066fed9d ==" | tee -a "$RES/pipeline.log"
for spec in "a2d0fbed:a2d0fbed9659499ec8440c2bc1e2fdce855bfb99" "066fed9d:066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5"; do
  name="${spec%%:*}"
  rev="${spec#*:}"
  dir="$R/llama_${name}"
  rm -rf "$dir"
  git clone https://github.com/cluaiz/llama.cpp.git "$dir" > "$RES/llama_${name}_build.log" 2>&1
  cd "$dir"
  git checkout "$rev" >> "$RES/llama_${name}_build.log" 2>&1
  echo "LLAMA_${name}_HEAD=$(git rev-parse HEAD)" >> "$RES/commit.txt"
  cmake -B build -DGGML_CUDA=ON >> "$RES/llama_${name}_build.log" 2>&1 && \
    cmake --build build --target llama-server -j8 >> "$RES/llama_${name}_build.log" 2>&1
  ec=$?
  echo "EXIT_build_llama_${name}=$ec" >> "$RES/exit_codes.txt"
  if [ -x "$dir/build/bin/llama-server" ]; then
    "$dir/build/bin/llama-server" --help > "$RES/llama_${name}_help.txt" 2>&1 || true
  fi
done
echo "LLAMA_BUILDS_DONE" | tee -a "$RES/pipeline.log"

if [ "$EC_BUILD" -eq 0 ]; then
  BIN="$R/src/target/release/cluaiz"
  export CLUAIZ_HOME="$R/home_speech"
  export CLUAIZ_PORT=8011
  rm -rf "$CLUAIZ_HOME"
  mkdir -p "$CLUAIZ_HOME"

  echo "== 4. PART A1 PULL SPEECH MODELS ==" | tee -a "$RES/pipeline.log"
  "$BIN" pull onnx-community/Kokoro-82M-v1.0-ONNX:uint8 2>&1 | tr '\r' '\n' > "$RES/pull_kokoro.txt"
  echo "EXIT_pull_kokoro=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"

  "$BIN" pull Edge0-AI/Audio8_TTS 2>&1 | tr '\r' '\n' > "$RES/pull_audio8.txt"
  echo "EXIT_pull_audio8=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"

  "$BIN" list > "$RES/speech_list.txt" 2>&1 || true
  ls -lR "$CLUAIZ_HOME/models/tts" > "$RES/tts_layout.txt" 2>&1 || true

  echo "== 5. PART C PUSHED MAIN TESTS ==" | tee -a "$RES/pipeline.log"
  cd "$R/src"
  CLUAIZ_HOME="$R/home_partc" cargo test --release -p cluaiz-agents > "$RES/test_agents.log" 2>&1
  echo "EXIT_test_agents=$?" >> "$RES/exit_codes.txt"

  CLUAIZ_HOME="$R/home_partc_sb" cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$RES/test_os_sandbox_real.log" 2>&1
  echo "EXIT_test_os_sandbox_real=$?" >> "$RES/exit_codes.txt"
  rm -rf "$R/home_partc" "$R/home_partc_sb"
fi

df -h / >> "$RES/disk_after_phase1.txt" 2>&1
echo "PHASE1_DONE" | tee -a "$RES/pipeline.log"
