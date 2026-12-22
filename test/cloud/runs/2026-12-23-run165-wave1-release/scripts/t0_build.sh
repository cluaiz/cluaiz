#!/usr/bin/env bash
# T0b: release build, WASM plugins, inputs.txt. Split from t0_setup.sh after attempt 1 failed (its PATH had no nvcc).
set -uo pipefail
. "$HOME/r165/scripts/env.sh"
L="$OUT/t0.log"; touch "$L"
say() { echo "$(date -u +%H:%M:%SZ) $*" | tee -a "$L"; }
# E_C=fcb36002015044591c7d58f4dae896c061f5aafb T_C=5ceece481eeaa8726696b1ef40ac7c4d64d575db A_C=1bb6479f7f435f14f98f7a9d9a97cc53066fcdd8
cd "$R/engine"
export CARGO_TARGET_DIR="$SHM/target"
s=$(date +%s)
cargo build --release -p cmd > "$OUT/engine_build_release.log" 2>&1; ec=$?
say "release build exit $ec seconds $(( $(date +%s)-s )) target $(du -sh "$SHM/target" | cut -f1)"
echo "ENGINE_BUILD_EXIT=$ec seconds=$(( $(date +%s)-s ))" >> "$OUT/engine_build_release.log"
[ $ec -eq 0 ] || { say T0_FAILED; exit 1; }
mkdir -p "$R/engine/target/release"
cp -a "$SHM/target/release/cluaiz" "$R/engine/target/release/"
find "$SHM/target/release" -maxdepth 1 -name 'lib*.so*' -exec cp -a {} "$R/engine/target/release/" \;
( unset CARGO_TARGET_DIR; for p in web-search http-request; do cd "$R/cluaiz-tools/plugins/$p"
    CARGO_TARGET_DIR="$SHM/wasm" cargo build --release --locked --target wasm32-unknown-unknown > "$OUT/wasm_$p.log" 2>&1; ec=$?; echo "EXIT=$ec" >> "$OUT/wasm_$p.log"; say "wasm $p exit $ec"
    mkdir -p "$R/wasm/$p"; cp package.json "$SHM/wasm/wasm32-unknown-unknown/release/cluaiz_plugin_${p//-/_}.wasm" "$R/wasm/$p/"; done )
{ echo "release build: $(tail -1 "$OUT/engine_build_release.log")"
  echo "version: $(CLUAIZ_HOME=$R/vhome "$BIN" --version 2>&1)"
  echo "root Cargo.toml: $(grep -m1 '^version' "$R/engine/Cargo.toml") $(grep -m1 '^channel' "$R/engine/Cargo.toml")"
  echo "exe bytes: $(stat -c %s "$BIN")"; sha256sum "$BIN" | sed "s#$HOME#~#"
  ls -l "$R/engine/target/release" | awk '{print $5,$9}'
  readelf -d "$BIN" | grep -iE 'rpath|runpath'
  sha256sum "$R"/wasm/*/*.wasm /usr/local/bin/agent-browser "$HOME/r163/node22/bin/node" "$CHROME_BIN" | sed "s#$HOME#~#"
  rustc --version; node --version; agent-browser --version; "$CHROME_BIN" --version; uname -r; grep PRETTY /etc/os-release
  nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader; bwrap --version; } > "$OUT/inputs.txt" 2>&1
df -h / /dev/shm >> "$L"
say T0_DONE
