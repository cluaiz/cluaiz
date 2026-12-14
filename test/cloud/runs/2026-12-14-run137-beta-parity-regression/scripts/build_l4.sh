#!/usr/bin/env bash
set -uo pipefail
mkdir -p ~/r137/results_l4 ~/r137/out
{
  uname -a
  cat /etc/os-release
  nvidia-smi
  free -h
  df -h
  nproc
} > ~/r137/results_l4/machine.txt 2>&1

cd ~/r104/src
{
  git rev-parse HEAD
  git status -s
  git -C engine/llama/llama.cpp rev-parse HEAD
} > ~/r137/results_l4/commit.txt 2>&1

source ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda
/usr/bin/time -v cargo build -p cmd --release
rc=$?
echo "BUILD_EXIT=$rc"
if [ "$rc" -eq 0 ] && [ -f target/release/cluaiz ]; then
  sha256sum target/release/cluaiz > ~/r137/results_l4/bin_sha256.txt
  cat ~/r137/results_l4/bin_sha256.txt
fi
exit "$rc"
