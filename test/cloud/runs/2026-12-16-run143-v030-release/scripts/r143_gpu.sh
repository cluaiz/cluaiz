#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r143_gpu"
DL="$R/dl"
BIN_DIR="$R/bin"
RES="$R/results"
HOME_GPU="$R/home"
mkdir -p "$DL" "$BIN_DIR" "$RES" "$HOME_GPU/models/chat" "$HOME_GPU/models/embedding" "$HOME_GPU/models/tts" "$HOME_GPU/models/stt"

{
  echo "DATE=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  uname -a
  grep -E '^(PRETTY_NAME|VERSION_ID|VERSION)=' /etc/os-release
  nvidia-smi
  free -h
  df -h /
  nproc
} > "$RES/machine.txt" 2>&1

echo "== 1. DOWNLOAD & VERIFY v0.3.0 LINUX X64 + CUDA 13 PACKS ==" | tee "$RES/pipeline.log"
BASE_URL="https://github.com/cluaiz/cluaiz/releases/download/v0.3.0"
curl -fLsS --retry 3 --retry-delay 2 "$BASE_URL/SHA256SUMS.txt" -o "$DL/SHA256SUMS.txt"

PACKS=(
  "cluaiz-0.3.0-linux-x64.tar.gz"
  "cluaiz-0.3.0-linux-x64-llama-cuda13.tar.gz"
  "cluaiz-0.3.0-linux-x64-onnx-cuda13.tar.gz"
  "cluaiz-0.3.0-linux-x64-cudart13.tar.gz"
)

: > "$RES/checksums_gpu.txt"
: > "$RES/tar_contents_gpu.txt"
for f in "${PACKS[@]}"; do
  curl -fLsS --retry 3 --retry-delay 2 "$BASE_URL/$f" -o "$DL/$f"
  (cd "$DL" && grep " $f\$" SHA256SUMS.txt | sha256sum -c -) >> "$RES/checksums_gpu.txt" 2>&1
  if [ "$?" -ne 0 ]; then
    echo "CHECKSUM_FAILED $f" | tee -a "$RES/pipeline.log"
    exit 1
  fi
  echo "=== $f ===" >> "$RES/tar_contents_gpu.txt"
  tar -tzf "$DL/$f" >> "$RES/tar_contents_gpu.txt" 2>&1
  tar -xzf "$DL/$f" -C "$BIN_DIR"
done

chmod +x "$BIN_DIR/cluaiz"
BIN="$BIN_DIR/cluaiz"
sha256sum "$BIN" > "$RES/bin_sha256.txt"
"$BIN" --version > "$RES/version.txt" 2>&1
ls -lh "$BIN_DIR" > "$RES/bin_dir_ls.txt" 2>&1
ldd "$BIN" "$BIN_DIR"/libggml-cuda*.so "$BIN_DIR"/libonnxruntime_providers_cuda*.so > "$RES/ldd_cuda.txt" 2>&1 || true

# Reuse cached GGUF & TTS models cleanly without modifying ~/.cluaiz
for srcroot in "$HOME/ch/models" "$HOME/homes/models/models" "$HOME/r142/home_gpu/models" "$HOME/r135/home/models"; do
  if [ -d "$srcroot" ]; then
    for sub in chat embedding tts stt; do
      if [ -d "$srcroot/$sub" ]; then
        for d in "$srcroot/$sub"/*; do
          [ -e "$d" ] || continue
          name=$(basename "$d")
          [ -e "$HOME_GPU/models/$sub/$name" ] || ln -s "$d" "$HOME_GPU/models/$sub/$name"
        done
      fi
    done
  fi
done

export CLUAIZ_HOME="$HOME_GPU"
export CLUAIZ_PORT=8011

"$BIN" status > "$RES/cluaiz_status.txt" 2>&1 || true
"$BIN" list > "$RES/models_before.txt" 2>&1 || true

# Pull Audio8 or Kokoro if missing
if ! ls "$HOME_GPU/models/tts"/*audio8* >/dev/null 2>&1; then
  "$BIN" pull Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4 2>&1 | tr '\r' '\n' > "$RES/pull_audio8.txt" || true
fi
if ! ls "$HOME_GPU/models/tts"/*kokoro* >/dev/null 2>&1; then
  "$BIN" pull onnx-community/Kokoro-82M-v1.0-ONNX:uint8 2>&1 | tr '\r' '\n' > "$RES/pull_kokoro.txt" || true
fi
"$BIN" list > "$RES/models_list.txt" 2>&1 || true

echo "== 2. RUN GPU SUITE (CUDA + SPEECH + 429 + 8-SLOTS + 30M SOAK) ==" | tee -a "$RES/pipeline.log"
python3 -B "$R/r143_gpu.py" "$BIN" "$RES" "$HOME_GPU" 30.0 > "$RES/gpu_py.log" 2>&1
EC_GPU=$?
echo "EXIT_gpu_py=$EC_GPU" > "$RES/exit_codes.txt"

rm -rf "$DL"
tar -czf "$R/results_gpu.tar.gz" -C "$RES" .
ls -lh "$R/results_gpu.tar.gz" | tee -a "$RES/pipeline.log"
echo "ALL_GPU_DONE $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$RES/pipeline.log"
