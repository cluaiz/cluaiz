#!/usr/bin/env bash
# After the pipeline: the shell check with its script fixed, and one repeat of each failed case (first results kept)
. "$HOME/r165/scripts/env.sh"; P="$OUT/repeat.log"; : > "$P"
mv "$OUT/shell" "$OUT/shell_attempt1"; mv "$OUT/t3" "$OUT/t3_attempt1"
bash "$R/scripts/run_shell.sh" >> "$P" 2>&1; echo "shell done $(date -u +%T)" >> "$P"
T5_DIR=t5_repeat T5_PROBE=1 R165_ONLY=gemini:B bash "$R/scripts/run_t5.sh" >> "$P" 2>&1; echo "t5 repeat done $(date -u +%T)" >> "$P"
bash "$R/scripts/run_t3.sh" >> "$P" 2>&1; echo "t3 repeat done $(date -u +%T)" >> "$P"
echo REPEAT_DONE >> "$P"
