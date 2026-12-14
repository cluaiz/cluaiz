#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
OUT="$HOME/r139/out"

python3 - <<'PY'
import json, pathlib
d = json.loads(pathlib.Path.home().joinpath("r139/out/cpu_recheck.json").read_text())
print("RERUN_ENABLE_DISABLE:", d["rerun_from"]["enable_disable"])
print("RERUN_WITHOUT_RENAME:", {k: d["rerun_from"]["without_rename"][k] for k in ("notes_after_initial", "notes_after_rerun_wait_step", "notes_after_rerun_s1")})
print("RERUN_WITH_RENAME:", {k: d["rerun_from"]["with_midrun_rename"][k] for k in ("notes_after_run", "notes_after_rerun_wait_step", "notes_after_rerun_s1")})
print("RERUN_WARNINGS:", d["rerun_from"]["server_warnings"])
print("STORES:", [(s["backend"], s["toggle"], s["on_db_after_restart"], s["on_files_after_restart"]["automations_count"], s["on_files_after_restart"]["get_enabled"], s["on_files_after_restart"]["runs_count"]) for s in d["stores"]])
print("REPLICA:", {k: d["replica_outbox"]["outage_and_replay"].get(k) for k in ("status_while_down", "status_after_rec_1", "status_after_rec_2", "psql_events_summary", "psql_duplicate_event_ids", "psql_notes", "psql_duplicate_note_ids")})
print("MULTIORG:", d["multiorg_copy"].get("copy_result"))
print("EMBEDDING:", {"retrieved": d["embedding_retrieval"].get("retrieved_expected_ref"), "retract": d["embedding_retrieval"].get("retract")})
PY

export CLUAIZ_TEST_DB_PASS="${CLUAIZ_TEST_DB_PASS:-$(openssl rand -hex 12)}"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 15432:5432 -e "POSTGRES_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e POSTGRES_DB=cluaiz_test postgres:16 >/dev/null
sudo docker run -d --name cluaiz-mysql -p 13306:3306 -e "MARIADB_ROOT_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e MARIADB_DATABASE=cluaiz_test mariadb:10.11 >/dev/null
sudo docker run -d --name cluaiz-mongo -p 37017:27017 mongo:8.0 >/dev/null

# Wait for real SQL acceptance (not initdb temp readiness)
for _ in $(seq 1 60); do
  sudo docker exec cluaiz-pg psql -U postgres -d cluaiz_test -c "SELECT 1;" >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >/dev/null 2>&1 || true
for _ in $(seq 1 60); do
  sudo docker exec cluaiz-mysql mariadb -h 127.0.0.1 -u root --password="${CLUAIZ_TEST_DB_PASS}" -e "SELECT 1;" >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-mysql mariadb -u root --password="${CLUAIZ_TEST_DB_PASS}" -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed;" >/dev/null 2>&1 || true
for _ in $(seq 1 60); do
  sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break
  sleep 2
done

export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:37017"

cd "$HOME/r139/src"
cargo test -p cluaiz-agents --release -- --nocapture > "$OUT/test_agents_full_with_dbs.log" 2>&1
EX=$?
echo "EXIT_agents_full_with_dbs=$EX" | tee -a "$OUT/exit_codes.txt"
grep -E "^test result:|^running |conformance passed|embeddings passed|two writers passed|FAILED" "$OUT/test_agents_full_with_dbs.log" || true
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
