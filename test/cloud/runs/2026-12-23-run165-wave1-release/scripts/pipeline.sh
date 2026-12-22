#!/usr/bin/env bash
# All tests that need no provider key, one after the other (they share port 8011 or the CPU)
. "$HOME/r165/scripts/env.sh"
P="$OUT/pipeline.log"
st() { echo "$(date -u +%H:%M:%SZ) START $1" >> "$P"; bash "$R/scripts/$1.sh" > "$OUT/$1.outer.log" 2>&1; echo "$(date -u +%H:%M:%SZ) END $1 exit=$?" >> "$P"; }
[ -x "$BIN" ] || st t0_build
[ -x "$BIN" ] || { echo NO_EXE >> "$P"; echo PIPELINE_DONE >> "$P"; exit 1; }
for s in ${STEPS:-run_nodes run_t3 run_shell run_t4 run_sql run_t5 run_cargo}; do st "$s"; done
echo PIPELINE_DONE >> "$P"
