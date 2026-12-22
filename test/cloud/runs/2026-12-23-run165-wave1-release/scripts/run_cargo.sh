#!/usr/bin/env bash
# T2b and T3 E3: cargo tests (test profile), build folder in memory. The release build folder of this run is dropped first.
set -uo pipefail
. "$HOME/r165/scripts/env.sh"
O="$OUT/cargo"; mkdir -p "$O"; cd "$R/engine"
rm -rf "$SHM/target" "$SHM/wasm"
export CARGO_TARGET_DIR="$SHM/test-target" CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
t() { local n=$1; shift; "$@" > "$O/$n.log" 2>&1; echo "$n exit=$?" >> "$O/exits.txt"; sed -i "s#$HOME#/home/<user>#g" "$O/$n.log"; }
: > "$O/exits.txt"
t os_sandbox_unit cargo test --locked -p cluaiz-agents --lib execution::os_sandbox
t os_sandbox_real cargo test --locked -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture
t cep_docs cargo test --locked -p cluaiz-api --no-default-features --test cep_docs
df -h / /dev/shm > "$O/df.txt"; echo CARGO_DONE >> "$O/exits.txt"
