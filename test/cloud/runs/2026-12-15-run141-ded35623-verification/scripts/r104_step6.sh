#!/usr/bin/env bash
set -uo pipefail
BIN="$HOME/cluaiz/target/release/cluaiz"
OUT="$HOME/r141/out"
HOME_BETA="$HOME/r141/home_beta"
rm -rf "$HOME_BETA"
mkdir -p "$HOME_BETA/models/chat"
for d in "$HOME/homes/models/models/chat/"*; do
  [ -d "$d" ] && ln -s "$d" "$HOME_BETA/models/chat/$(basename "$d")"
done
MODEL_ID=$(ls -1 "$HOME/r141/home_cpu/models/chat" | head -n1 || true)
if [ -n "${MODEL_ID:-}" ] && [ -d "$HOME/r141/home_cpu/models/chat/$MODEL_ID" ]; then
  ln -s "$HOME/r141/home_cpu/models/chat/$MODEL_ID" "$HOME_BETA/models/chat/$MODEL_ID"
fi
python3 -u "$HOME/r141/scripts/r104_beta_sqlite.py" "$BIN" "$OUT" "$HOME_BETA" > "$OUT/beta_regression_run.log" 2>&1
rc=$?
sed -i '/^EXIT_beta_regression=/d' "$OUT/exit_codes.txt"
echo "EXIT_beta_regression=$rc" >> "$OUT/exit_codes.txt"
echo "BETA_RERUN_DONE rc=$rc"
