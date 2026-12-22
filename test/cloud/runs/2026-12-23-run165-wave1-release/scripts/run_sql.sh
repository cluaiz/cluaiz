#!/usr/bin/env bash
# T1 SQL with the right output shape and a query that has more than 100 rows
set -uo pipefail
. "$HOME/r165/scripts/env.sh"; . "$R/scripts/server.sh"; fixture_env
export R165_OUT="$OUT/sql"; rm -rf "$R165_OUT"; mkdir -p "$R165_OUT"
start_home sql; start_server "$R165_OUT/server.log" || exit 2
node "$R/scripts/sql_cap.cjs" > "$R165_OUT/run.log" 2>&1; echo "SQL_EXIT=$?" >> "$R165_OUT/run.log"
stop_server
