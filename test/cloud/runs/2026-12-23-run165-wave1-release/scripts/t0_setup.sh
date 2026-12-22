#!/usr/bin/env bash
# T0: sources at the exact commits, release build, WASM plugins; App npm ci on a clean clone (in parallel).
set -uo pipefail
. "$HOME/r165/scripts/env.sh"
L="$OUT/t0.log"; : > "$L"
say() { echo "$(date -u +%H:%M:%SZ) $*" | tee -a "$L"; }
E_C=fcb36002015044591c7d58f4dae896c061f5aafb T_C=5ceece481eeaa8726696b1ef40ac7c4d64d575db A_C=1bb6479f7f435f14f98f7a9d9a97cc53066fcdd8
get() { # name base-repo bundle commit
  git clone --quiet --no-checkout "$2" "$R/$1" && git -C "$R/$1" fetch --quiet "$R/$3" "$5" && git -C "$R/$1" checkout --quiet --detach "$4"
  say "$1 $(git -C "$R/$1" rev-parse HEAD) want $4"
}
get engine "$HOME/r163/engine" engine.bundle $E_C main
get cluaiz-tools "$HOME/r163/tools" tools.bundle $T_C main
get cluaiz-app "$HOME/r164/cluaiz-app" app.bundle $A_C HEAD
rm -rf "$R/engine/engine/llama/llama.cpp"
cp -a "$HOME/r163/engine/engine/llama/llama.cpp" "$R/engine/engine/llama/llama.cpp"
mkdir -p "$R/engine/.git/modules"; cp -a "$HOME/r163/engine/.git/modules/." "$R/engine/.git/modules/"
{ for r in engine cluaiz-tools cluaiz-app; do echo "$r $(git -C "$R/$r" rev-parse HEAD)"; done
  echo "llama.cpp $(git -C "$R/engine/engine/llama/llama.cpp" rev-parse HEAD) pinned $(git -C "$R/engine" ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')"
  echo "engine status:"; git -C "$R/engine" status --short; echo "tools status:"; git -C "$R/cluaiz-tools" status --short; } > "$OUT/commit.txt" 2>&1

( cd "$R/cluaiz-app"; s=$(date +%s); npm ci --no-audit --no-fund > "$OUT/npm_ci.log" 2>&1; ec=$?
  echo "NPM_CI_EXIT=$ec seconds=$(( $(date +%s)-s ))" >> "$OUT/npm_ci.log"; say "npm ci exit $ec"
  npm run build:extensions > "$OUT/build_extensions.log" 2>&1; echo "BUILD_EXTENSIONS_EXIT=$?" >> "$OUT/build_extensions.log"
  git status --short > "$OUT/app_git_status.txt"; say "app ready" ) &
APP=$!

wait $APP
say SETUP_DONE
