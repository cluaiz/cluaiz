#!/usr/bin/env bash
# Run 103: the memory store tests (conformance + embeddings lifecycle) against Postgres, MariaDB and
# MongoDB in WSL, from Windows Git Bash. Databases: setup_wsl_databases.sh (empty ones are made here).
# Usage: bash run_store_tests.sh <out file>
set -u
OUT=${1:-store_tests.out}
ROOT=$(cd "$(dirname "$0")/../../../../.." && pwd)
WSLIP=$(wsl -d Ubuntu -- hostname -I | awk '{print $1}')
wsl -d Ubuntu -u root -- bash -lc "su postgres -c 'psql -q -c \"DROP DATABASE IF EXISTS cluaiz_embed\" -c \"CREATE DATABASE cluaiz_embed OWNER cluaiz_e\" -c \"DROP DATABASE IF EXISTS cluaiz_embed2\" -c \"CREATE DATABASE cluaiz_embed2 OWNER cluaiz_e\"'; mysql -e 'DROP DATABASE IF EXISTS cluaiz_embed; CREATE DATABASE cluaiz_embed; DROP DATABASE IF EXISTS cluaiz_embed2; CREATE DATABASE cluaiz_embed2'"
export CLUAIZ_TEST_POSTGRES_URL="postgres://cluaiz_e:cluaiz_e@$WSLIP:5432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://cluaiz_e:cluaiz_e@$WSLIP:3306/cluaiz_embed"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://cluaiz_e:cluaiz_e@$WSLIP:5432/cluaiz_embed2"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://cluaiz_e:cluaiz_e@$WSLIP:3306/cluaiz_embed2"
export CLUAIZ_TEST_MONGODB_URL="mongodb://$WSLIP:27017"
cd "$ROOT"
cargo test -p cluaiz-agents --lib memory:: -- --nocapture --test-threads=${THREADS:-4} > "$OUT" 2>&1
echo "exit $?" >> "$OUT"
grep -E "passed$|test result|FAILED|panicked" "$OUT"
