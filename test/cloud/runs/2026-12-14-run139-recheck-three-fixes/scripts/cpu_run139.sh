#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env

OUT="$HOME/r139/out"
SRC="$HOME/r139/src"
MODELS="$HOME/homes/models/models"
mkdir -p "$OUT" "$HOME/r139"

echo "== 1. MACHINE & SANDBOX PROBE =="
{
  uname -a
  cat /etc/os-release
  nproc
  free -h
  df -h /
  bwrap --version 2>&1 || true
} > "$OUT/machine.txt"

{
  id
  cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>&1 || true
  cat /proc/sys/kernel/unprivileged_userns_clone 2>&1 || true
  bwrap --ro-bind / / true 2>&1
  echo "BWRAP_PROBE_EXIT=$?"
} > "$OUT/bwrap_probe.txt" 2>&1

echo "== 2. CLEAN CHECKOUT 8ebe2623 & PATCH =="
rm -rf "$SRC"
git clone -q --local "$HOME/cluaiz" "$SRC"
cd "$SRC"
git checkout -q -f 8ebe262363d2f5e1c0ab91bf14afd40e9b932444
git submodule update --init --recursive engine/llama/llama.cpp 2>&1 || true
# If llama.cpp submodule is local inside ~/cluaiz, sync it locally without network bloat
if [ -d "$HOME/cluaiz/engine/llama/llama.cpp/.git" ]; then
  git clone -q --local "$HOME/cluaiz/engine/llama/llama.cpp" "$SRC/engine/llama/llama.cpp" 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" checkout -q "$(git -C "$SRC" ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')" 2>/dev/null || true
fi

{
  echo "BASE_HEAD=$(git rev-parse HEAD)"
  echo "SUBMODULE_HEAD=$(git -C engine/llama/llama.cpp rev-parse HEAD 2>&1 || true)"
  sha256sum "$HOME/r139/2026-12-14-run137-recheck.patch"
  git apply --check "$HOME/r139/2026-12-14-run137-recheck.patch"
  echo "APPLY_CHECK_EXIT=$?"
} > "$OUT/patch_verify.txt" 2>&1

git apply "$HOME/r139/2026-12-14-run137-recheck.patch" >> "$OUT/patch_verify.txt" 2>&1
echo "GIT_APPLY_EXIT=$?" >> "$OUT/patch_verify.txt"
git status --short >> "$OUT/patch_verify.txt"
git diff --stat >> "$OUT/patch_verify.txt"

echo "== 3. BUILD ENGINE RELEASE (CPU) =="
AVAIL_KB=$(df -k --output=avail / | tail -n1 | tr -d ' ')
echo "AVAIL_KB_BEFORE_BUILD=$AVAIL_KB" > "$OUT/build.log"
# Reuse existing ~/cluaiz/target if root disk has < 14 GB free to avoid ENOSPC; otherwise isolated target in $SRC/target
if [ "$AVAIL_KB" -lt 14000000 ]; then
  export CARGO_TARGET_DIR="$HOME/cluaiz/target"
  echo "USING_WARM_TARGET=$CARGO_TARGET_DIR" >> "$OUT/build.log"
else
  export CARGO_TARGET_DIR="$SRC/target"
  echo "USING_ISOLATED_TARGET=$CARGO_TARGET_DIR" >> "$OUT/build.log"
fi
cargo build -p cmd --release --no-default-features >> "$OUT/build.log" 2>&1
B_EXIT=$?
echo "BUILD_EXIT=$B_EXIT" | tee -a "$OUT/build.log"
BIN="$CARGO_TARGET_DIR/release/cluaiz"
sha256sum "$BIN" > "$OUT/bin_sha256.txt" 2>&1

echo "== 4. DISPOSABLE DOCKER DATABASES =="
export CLUAIZ_TEST_DB_PASS="${CLUAIZ_TEST_DB_PASS:-$(openssl rand -hex 12)}"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo cluaiz-pg-rep 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 15432:5432 \
  -e "POSTGRES_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e POSTGRES_DB=cluaiz_test \
  postgres:16 > "$OUT/docker_pg.log" 2>&1
sudo docker run -d --name cluaiz-mysql -p 13306:3306 \
  -e "MARIADB_ROOT_PASSWORD=${CLUAIZ_TEST_DB_PASS}" -e MARIADB_DATABASE=cluaiz_test \
  mariadb:10.11 > "$OUT/docker_mysql.log" 2>&1
sudo docker run -d --name cluaiz-mongo -p 37017:27017 \
  mongo:8.0 > "$OUT/docker_mongo.log" 2>&1

for _ in $(seq 1 60); do sudo docker exec cluaiz-pg pg_isready -U postgres >/dev/null 2>&1 && break; sleep 2; done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >> "$OUT/docker_pg.log" 2>&1 || true
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_r139;" >> "$OUT/docker_pg.log" 2>&1 || true
for _ in $(seq 1 60); do sudo docker exec cluaiz-mysql mariadb-admin ping -h 127.0.0.1 -u root --password="${CLUAIZ_TEST_DB_PASS}" --silent >/dev/null 2>&1 && break; sleep 2; done
sudo docker exec cluaiz-mysql mariadb -u root --password="${CLUAIZ_TEST_DB_PASS}" -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed; CREATE DATABASE IF NOT EXISTS cluaiz_r139;" >> "$OUT/docker_mysql.log" 2>&1 || true
for _ in $(seq 1 60); do sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break; sleep 2; done
sudo docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}' > "$OUT/docker_ps.txt"

export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:15432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:${CLUAIZ_TEST_DB_PASS}@127.0.0.1:13306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:37017"

echo "== 5. RUST TARGETED + COMPLETE RECHECK TESTS =="
cargo test -p cluaiz-agents --release --lib linux_kill_treats_the_negative_group_id_as_an_operand -- --nocapture > "$OUT/test_kill_arg.log" 2>&1
echo "EXIT_kill_arg=$?" > "$OUT/exit_codes.txt"

cargo test -p cluaiz-agents --release --lib a_timeout_also_ends_what_the_command_started -- --nocapture > "$OUT/test_timeout_child.log" 2>&1
echo "EXIT_timeout_child=$?" >> "$OUT/exit_codes.txt"
ps -ef | grep -E "sleep [0-9]" | grep -v grep > "$OUT/post_timeout_ps.txt" || echo "NO_SURVIVING_SLEEP_PROCESSES" > "$OUT/post_timeout_ps.txt"

cargo test -p cluaiz-agents --release -- --nocapture > "$OUT/test_agents_full.log" 2>&1
echo "EXIT_agents_full=$?" >> "$OUT/exit_codes.txt"

cargo test -p cluaiz-agents --release --test os_sandbox_real -- --ignored --nocapture > "$OUT/test_os_sandbox.log" 2>&1
echo "EXIT_os_sandbox=$?" >> "$OUT/exit_codes.txt"

cargo test -p cluaiz-automation-host --release -- --nocapture > "$OUT/test_automation_host.log" 2>&1
echo "EXIT_automation_host=$?" >> "$OUT/exit_codes.txt"

cargo test -p onnx-engine --release nested_cuda_test_uses_one_complete_provider_pair -- --nocapture > "$OUT/test_onnx_nested_unit.log" 2>&1
echo "EXIT_onnx_nested=$?" >> "$OUT/exit_codes.txt"

echo "== 6. LIVE CPU RECHECK SUITE =="
ls -la "$MODELS" "$MODELS/chat" "$MODELS/embedding" > "$OUT/models_available.txt" 2>&1 || true
python3 -u "$HOME/r139/scripts/cpu_recheck.py" "$BIN" "$OUT" "$MODELS" > "$OUT/cpu_recheck_run.log" 2>&1
echo "EXIT_cpu_recheck=$?" >> "$OUT/exit_codes.txt"

echo "== 7. TEARDOWN CONTAINERS & DONE =="
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo cluaiz-pg-rep 2>/dev/null || true
df -h / > "$OUT/disk_after.txt"
echo "CPU_RUN139_COMPLETE"
