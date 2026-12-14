#!/bin/bash
set -eu
cd ~/r140
source ~/.cargo/env
export CLUAIZ_HOME="$PWD/home" CLUAIZ_PORT=8011 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR="$PWD/target"
mkdir -p "$CLUAIZ_HOME" src
out="$PWD/out"
trap 'echo $? > "$out/exit"' EXIT
echo 'ff1006ee3a1dbb30beb0ca5e812e876946983a851180702463d7f90974ded756  source.tgz
af3e1bbc38b362b0e9ab60e91c2db9876ecbc173cd4e9c2da0179b537db5840a  owner.patch' | sha256sum -c -
tar xzf source.tgz -C src
cd src
sed -i 's/\r$//' automation/README.md automation/host/src/record_copy.rs automation/host/src/test_store_primary.rs
git apply --check ../owner.patch
git apply ../owner.patch
test ! -f engine/llama/llama.cpp/CMakeLists.txt
python3 -B test/cep/test_context_overlap.py
cargo build -p cmd > "$out/build.log" 2>&1
native=$(find "$CARGO_TARGET_DIR/debug/build" -path '*/out/llama.cpp/.git' -type d -print)
test -d "$native"
git -C "$native/.." rev-parse HEAD
test "$(git -C "$native/.." rev-parse HEAD)" = "$(cat engine/llama/llama-revision.txt)"
sha256sum "$CARGO_TARGET_DIR/debug/cluaiz"
status=0
for name in cluaiz-automation-host cluaiz-runtime; do
 cargo test -p "$name" > "$out/$name.log" 2>&1 || status=1
done
exit "$status"
