#!/usr/bin/env bash
# Run 107: clean checkout of the Engine (public repo + local bundle) with the synced fork, then the release build
set -eux
cd ~/r104
[ -d src ] || git clone -q https://github.com/cluaiz/cluaiz.git src
cd src
git fetch -q ~/r104/p.bundle HEAD:r107
git checkout -q r107
git submodule update --init engine/llama/llama.cpp || true
cd engine/llama/llama.cpp
git fetch -q https://github.com/cluaiz/llama.cpp.git cluaiz-main
git fetch -q ~/r104/s.bundle merge-upstream-2026-12-05:sync
git checkout -q "$(git -C ~/r104/src ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')"
git log --oneline -1
cd ~/r104/src
git log --oneline -1
source ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda
/usr/bin/time -v cargo build -p cmd --release 2>&1 | tail -40
ls -la target/release/cluaiz
echo BUILDDONE
