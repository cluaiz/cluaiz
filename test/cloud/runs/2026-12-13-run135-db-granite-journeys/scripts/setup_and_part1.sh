#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
OUT="$HOME/r135/out"
mkdir -p "$OUT"

echo "== MACHINE_INFO $(date -u +%T)"
{
  uname -a
  nproc
  free -h
  df -h /
} > "$OUT/machine.txt"

echo "== SYNC_SOURCE $(date -u +%T)"
cd "$HOME/cluaiz"
git reset --hard e063491bda3b75d3488199d1b0e799c1f0824165
git clean -fd -e target/ -e target
git fetch "$HOME/r135/inc135.bundle" HEAD:refs/heads/r135-base
git checkout -f r135-base
git apply "$HOME/r135/tracked.patch"
tar -xzf "$HOME/r135/untracked.tar.gz" -C "$HOME/cluaiz"
git rev-parse HEAD > "$OUT/commit.txt"
sha256sum "$HOME/r135/tracked.patch" "$HOME/r135/untracked.tar.gz" > "$OUT/source_hashes.txt"
git status --short > "$OUT/git_status.txt"

echo "== INSTALL_DOCKER_BWRAP $(date -u +%T)"
sudo apt-get update -qq > "$OUT/apt.log" 2>&1
sudo apt-get install -y -qq docker.io bubblewrap >> "$OUT/apt.log" 2>&1
sudo systemctl start docker || true
sudo usermod -aG docker "$USER" || true
bwrap --version > "$OUT/bwrap_version.txt" 2>&1 || true

echo "== START_DBS $(date -u +%T)"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 5432:5432 \
  -e POSTGRES_PASSWORD=cluaizpass -e POSTGRES_DB=cluaiz_test \
  postgres:16 > "$OUT/docker_pg.log" 2>&1
sudo docker run -d --name cluaiz-mysql -p 3306:3306 \
  -e MARIADB_ROOT_PASSWORD=cluaizpass -e MARIADB_DATABASE=cluaiz_test \
  mariadb:10.11 > "$OUT/docker_mysql.log" 2>&1
sudo docker run -d --name cluaiz-mongo -p 27017:27017 \
  mongo:8.0 > "$OUT/docker_mongo.log" 2>&1

for i in $(seq 1 60); do
  sudo docker exec cluaiz-pg pg_isready -U postgres >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >> "$OUT/docker_pg.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mysql mariadb-admin ping -h 127.0.0.1 -u root -pcluaizpass --silent >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-mysql mariadb -u root -pcluaizpass -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed;" >> "$OUT/docker_mysql.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break
  sleep 2
done
echo "DBS_READY $(date -u +%T)"

FEAT_FLAG="--no-default-features"
if command -v nvcc >/dev/null 2>&1; then
  FEAT_FLAG=""
fi
echo "FEAT_FLAG=$FEAT_FLAG"

echo "== BUILD $(date -u +%T)"
cargo build -p cmd --release $FEAT_FLAG > "$OUT/build.log" 2>&1
B_EXIT=$?
echo "BUILD_EXIT=$B_EXIT"
echo "BUILD_EXIT=$B_EXIT" >> "$OUT/build.log"
if [ -f "$HOME/cluaiz/target/release/cluaiz" ]; then
  sha256sum "$HOME/cluaiz/target/release/cluaiz" > "$OUT/binary_sha256.txt"
fi

export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:cluaizpass@127.0.0.1:5432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:cluaizpass@127.0.0.1:5432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:cluaizpass@127.0.0.1:3306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:cluaizpass@127.0.0.1:3306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:27017"

echo "== CRATE_TESTS_WITH_DBS $(date -u +%T)"
for pkg in cluaiz-agents cluaiz-api cluaiz-automation-host; do
  echo "--- $pkg $(date -u +%T) ---"
  cargo test --release $FEAT_FLAG -p "$pkg" -- --nocapture > "$OUT/test_${pkg}.log" 2>&1
  EX=$?
  echo "EXIT_${pkg}=${EX}" >> "$OUT/test_summary.txt"
  grep -E "^test result:|^running " "$OUT/test_${pkg}.log" >> "$OUT/test_summary.txt" || true
done

echo "== SANDBOX_IGNORED_TESTS $(date -u +%T)"
cargo test --release $FEAT_FLAG -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$OUT/test_os_sandbox_real.log" 2>&1
echo "EXIT_os_sandbox_real=$?" >> "$OUT/test_summary.txt"
grep -E "^test |^test result:" "$OUT/test_os_sandbox_real.log" >> "$OUT/test_summary.txt" || true

echo "== PART1_DONE $(date -u +%T)"
