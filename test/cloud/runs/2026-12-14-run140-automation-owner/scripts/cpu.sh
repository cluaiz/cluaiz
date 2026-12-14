#!/bin/bash
set -eu
cd ~/r140
source ~/.cargo/env
export CLUAIZ_HOME="$PWD/home" CLUAIZ_PORT=8011 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR="$PWD/target"
mkdir -p "$CLUAIZ_HOME" src
out="$PWD/out"
cd src
cargo test -p cluaiz-automation-host > ../out/host.log 2>&1 || echo failed > ../out/host.failed
cargo test -p cluaiz-runtime --no-default-features > ../out/runtime.log 2>&1 || echo failed > ../out/runtime.failed
cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > ../out/sandbox.log 2>&1 || echo failed > ../out/sandbox.failed
echo complete > ../out/cpu.end
