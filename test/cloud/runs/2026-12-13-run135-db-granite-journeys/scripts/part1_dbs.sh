#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
OUT="$HOME/r135/out"
mkdir -p "$OUT"
cd "$HOME/cluaiz"

echo "== START_DOCKER_DBS_ALT_PORTS $(date -u +%T)"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 15432:5432 \
  -e POSTGRES_PASSWORD=cluaizpass -e POSTGRES_DB=cluaiz_test \
  postgres:16 > "$OUT/docker_pg_run.log" 2>&1
sudo docker run -d --name cluaiz-mysql -p 13306:3306 \
  -e MARIADB_ROOT_PASSWORD=cluaizpass -e MARIADB_DATABASE=cluaiz_test \
  mariadb:10.11 > "$OUT/docker_mysql_run.log" 2>&1
sudo docker run -d --name cluaiz-mongo -p 37017:27017 \
  mongo:8.0 > "$OUT/docker_mongo_run.log" 2>&1

for i in $(seq 1 60); do
  sudo docker exec cluaiz-pg pg_isready -U postgres >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >> "$OUT/docker_pg_run.log" 2>&1 || true
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_live;" >> "$OUT/docker_pg_run.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mysql mariadb-admin ping -h 127.0.0.1 -u root -pcluaizpass --silent >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-mysql mariadb -u root -pcluaizpass -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed; CREATE DATABASE IF NOT EXISTS cluaiz_live;" >> "$OUT/docker_mysql_run.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break
  sleep 2
done
sudo docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}' > "$OUT/docker_ps.txt"
cat "$OUT/docker_ps.txt"

export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:cluaizpass@127.0.0.1:15432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:cluaizpass@127.0.0.1:15432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:cluaizpass@127.0.0.1:13306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:cluaizpass@127.0.0.1:13306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:37017"

echo "== RUN_MEMORY_DB_TESTS $(date -u +%T)"
cargo test --release --no-default-features -p cluaiz-agents --lib -- memory:: --nocapture > "$OUT/test_memory_dbs.log" 2>&1
echo "EXIT_memory_dbs=$?" | tee -a "$OUT/test_memory_dbs.log"

echo "== RECHECK_TIMEOUT_TEST $(date -u +%T)"
cargo test --release --no-default-features -p cluaiz-agents --lib -- execution::terminal_runner::tests::a_timeout_also_ends_what_the_command_started --nocapture > "$OUT/test_terminal_timeout.log" 2>&1
echo "EXIT_timeout_test=$?" | tee -a "$OUT/test_terminal_timeout.log"

echo "== CHECK_CACHED_MODELS $(date -u +%T)"
find "$HOME/homes" -maxdepth 4 -iname '*.gguf' > "$OUT/cached_models.txt" 2>/dev/null || true
cat "$OUT/cached_models.txt"
echo "== PART1_DBS_DONE $(date -u +%T)"
