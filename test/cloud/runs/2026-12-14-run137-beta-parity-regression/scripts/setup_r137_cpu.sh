#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
OUT="$HOME/r137/out"
mkdir -p "$OUT"

echo "== MACHINE_INFO $(date -u +%T)"
{
  uname -a
  nproc
  free -h
  df -h /
  bwrap --version 2>&1 || true
} > "$OUT/machine.txt"

echo "== SYNC_AC347DEA $(date -u +%T)"
cd "$HOME/cluaiz"
git checkout -f r135-base 2>/dev/null || true
git reset --hard 5a915a8e2fcb6d3065b2252db2176b8ce391a012
git clean -fd -e target/ -e target
git fetch "$HOME/r137/inc137_from_r135.bundle" refs/heads/main:refs/heads/r137-8ebe2623
git checkout -f r137-8ebe2623
git reset --hard 8ebe262363d2f5e1c0ab91bf14afd40e9b932444
git clean -fd -e target/ -e target
git rev-parse HEAD > "$OUT/commit.txt"
git status --short > "$OUT/git_status.txt"

echo "== START_FRESH_DBS $(date -u +%T)"
export CLUAIZ_TEST_DB_PASS="${CLUAIZ_TEST_DB_PASS:-$(openssl rand -hex 12)}"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 15432:5432 \
  -e "POSTGRES_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e POSTGRES_DB=cluaiz_test \
  postgres:16 > "$OUT/docker_pg.log" 2>&1
sudo docker run -d --name cluaiz-mysql -p 13306:3306 \
  -e "MARIADB_ROOT_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e MARIADB_DATABASE=cluaiz_test \
  mariadb:10.11 > "$OUT/docker_mysql.log" 2>&1
sudo docker run -d --name cluaiz-mongo -p 37017:27017 \
  mongo:8.0 > "$OUT/docker_mongo.log" 2>&1

for i in $(seq 1 60); do
  sudo docker exec cluaiz-pg pg_isready -U postgres >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >> "$OUT/docker_pg.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mysql mariadb-admin ping -h 127.0.0.1 -u root --password="${CLUAIZ_TEST_DB_PASS}" --silent >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-mysql mariadb -u root --password="${CLUAIZ_TEST_DB_PASS}" -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed;" >> "$OUT/docker_mysql.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break
  sleep 2
done
sudo docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}' > "$OUT/docker_ps.txt"

echo "== BUILD_CPU $(date -u +%T)"
cargo build -p cmd --release --no-default-features > "$OUT/build.log" 2>&1
B_EXIT=$?
echo "BUILD_EXIT=$B_EXIT" | tee -a "$OUT/build.log"
if [ -f "$HOME/cluaiz/target/release/cluaiz" ]; then
  sha256sum "$HOME/cluaiz/target/release/cluaiz" > "$OUT/binary_sha256.txt"
fi

export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:37017"

echo "== CRATE_TESTS_WITH_DBS $(date -u +%T)"
for pkg in cluaiz-core cluaiz-agents cluaiz-api cluaiz-automation-host; do
  echo "--- $pkg $(date -u +%T) ---"
  cargo test --release --no-default-features -p "$pkg" -- --nocapture > "$OUT/test_${pkg}.log" 2>&1
  EX=$?
  echo "EXIT_${pkg}=${EX}" >> "$OUT/test_summary.txt"
  grep -E "^test result:|^running |conformance passed|embeddings passed|two writers passed|FAILED" "$OUT/test_${pkg}.log" >> "$OUT/test_summary.txt" || true
done

echo "== PART1_CRATES_DONE $(date -u +%T)"
