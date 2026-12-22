#!/usr/bin/env bash
# T5: keys come from two files (mode 600) into environment variables; never on a command line, never printed.
set -uo pipefail
. "$HOME/r165/scripts/env.sh"; . "$R/scripts/server.sh"
export R165_OUT="$OUT/${T5_DIR:-t5}"; rm -rf "$R165_OUT"; mkdir -p "$R165_OUT"
K="$R/keys"; umask 077
[ -s "$K/groq" ] && { GROQ_API_KEY=$(head -n1 "$K/groq" | tr -d '\r" '); export GROQ_API_KEY; }
[ -s "$K/gemini.env" ] && { GEMINI_API_KEY=$(sed -n 's/^API=//p' "$K/gemini.env" | head -n1 | tr -d '\r" '); export GEMINI_API_KEY; }
start_home t5
start_server "$R165_OUT/server.log" || exit 2
node "$R/scripts/t5_models.cjs" > "$R165_OUT/run.log" 2>&1; echo "T5_EXIT=$?" >> "$R165_OUT/run.log"
[ -n "${T5_PROBE:-}" ] && node "$R/scripts/gemini_call_probe.cjs" > "$R165_OUT/probe.log" 2>&1
stop_server
# Counts only: how many result or home files hold a key
n=0; for v in GROQ_API_KEY GEMINI_API_KEY; do [ -n "${!v:-}" ] && n=$((n + $(grep -rlF -f <(printf '%s' "${!v}") "$OUT" "$CLUAIZ_HOME" | wc -l))); done
echo "KEY_IN_FILES=$n" >> "$R165_OUT/run.log"
