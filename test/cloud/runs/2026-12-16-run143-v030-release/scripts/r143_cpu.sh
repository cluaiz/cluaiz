#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r143"
DL="$R/dl"
BIN_DIR="$R/bin"
RES="$R/results"
SRC="$R/src"
mkdir -p "$DL" "$BIN_DIR" "$RES" "$R/home_core" "$R/home_db"

{
  echo "DATE=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  uname -a
  grep -E '^(PRETTY_NAME|VERSION_ID|VERSION)=' /etc/os-release
  free -h
  df -h /
  nproc
  docker --version
  cargo --version
} > "$RES/machine.txt" 2>&1

echo "== 1. DOWNLOAD & VERIFY OFFICIAL v0.3.0 RELEASE BINARY ==" | tee "$RES/pipeline.log"
BASE_URL="https://github.com/cluaiz/cluaiz/releases/download/v0.3.0"
TAR_FILE="cluaiz-0.3.0-linux-x64.tar.gz"
[ -f "$DL/SHA256SUMS.txt" ] || curl -fLsS --retry 3 --retry-delay 2 "$BASE_URL/SHA256SUMS.txt" -o "$DL/SHA256SUMS.txt"
[ -f "$DL/$TAR_FILE" ] || curl -fLsS --retry 3 --retry-delay 2 "$BASE_URL/$TAR_FILE" -o "$DL/$TAR_FILE"
(cd "$DL" && grep " $TAR_FILE\$" SHA256SUMS.txt | sha256sum -c -) > "$RES/checksum_cpu.txt" 2>&1
EC_SUM=$?
echo "EXIT_checksum=$EC_SUM" > "$RES/exit_codes.txt"
cat "$RES/checksum_cpu.txt" | tee -a "$RES/pipeline.log"
if [ "$EC_SUM" -ne 0 ]; then
  echo "CHECKSUM_FAILED" | tee -a "$RES/pipeline.log"
  exit 1
fi

tar -tzf "$DL/$TAR_FILE" > "$RES/tar_contents_cpu.txt" 2>&1
tar -xzf "$DL/$TAR_FILE" -C "$BIN_DIR"
chmod +x "$BIN_DIR/cluaiz"
BIN="$BIN_DIR/cluaiz"
sha256sum "$BIN" > "$RES/bin_sha256.txt" 2>&1
"$BIN" --version > "$RES/version.txt" 2>&1
cat "$RES/version.txt" "$RES/bin_sha256.txt" | tee -a "$RES/pipeline.log"

# Reset mutable state dirs cleanly while keeping already-downloaded TTS models if present
rm -rf "$R/home_core/config" "$R/home_core/memory" "$R/home_core/workspace" "$R/home_core/session.token" "$R/home_core"/*.log "$R/home_core"/*.db
rm -rf "$R/home_db" && mkdir -p "$R/home_db"

echo "== 2. PULL CHECKS (b8d9c2fa refusal + Kokoro + Audio8) ==" | tee -a "$RES/pipeline.log"
export CLUAIZ_HOME="$R/home_core"
export CLUAIZ_PORT=8011
set +e
"$BIN" pull nonexistent-owner-r143/nonexistent-repo-r143 2>&1 | tr '\r' '\n' > "$RES/pull_missing_b8d9c2fa.txt"
echo "EXIT_pull_missing=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"

if ls "$R/home_core/models/tts"/*kokoro* >/dev/null 2>&1; then
  echo "CACHED_OK kokoro" > "$RES/pull_kokoro.txt"
  echo "EXIT_pull_kokoro=0" >> "$RES/exit_codes.txt"
else
  "$BIN" pull onnx-community/Kokoro-82M-v1.0-ONNX:uint8 2>&1 | tr '\r' '\n' > "$RES/pull_kokoro.txt"
  echo "EXIT_pull_kokoro=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"
fi

if ls "$R/home_core/models/tts"/*audio8* >/dev/null 2>&1; then
  echo "CACHED_OK audio8" > "$RES/pull_audio8.txt"
  echo "EXIT_pull_audio8=0" >> "$RES/exit_codes.txt"
else
  "$BIN" pull Edge0/Audio8-TTS-Preview-0.6B-ONNX-INT4 2>&1 | tr '\r' '\n' > "$RES/pull_audio8.txt"
  echo "EXIT_pull_audio8=${PIPESTATUS[0]}" >> "$RES/exit_codes.txt"
fi
set -e

echo "== 3. START DOCKER DBS FOR LIVE & CRATE TESTS ==" | tee -a "$RES/pipeline.log"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo 2>/dev/null || true
sudo docker run -d --name cluaiz-pg -p 15432:5432 \
  -e POSTGRES_PASSWORD=<DB_PASS> -e POSTGRES_DB=cluaiz_test \
  postgres:16 > "$RES/docker_pg.log" 2>&1
sudo docker run -d --name cluaiz-mysql -p 13306:3306 \
  -e MARIADB_ROOT_PASSWORD=<DB_PASS> -e MARIADB_DATABASE=cluaiz_test \
  mariadb:10.11 > "$RES/docker_mysql.log" 2>&1
sudo docker run -d --name cluaiz-mongo -p 37017:27017 \
  mongo:8.0 > "$RES/docker_mongo.log" 2>&1

for i in $(seq 1 60); do
  sudo docker exec cluaiz-pg pg_isready -U postgres >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_embed;" >> "$RES/docker_pg.log" 2>&1 || true
sudo docker exec cluaiz-pg psql -U postgres -c "CREATE DATABASE cluaiz_live;" >> "$RES/docker_pg.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mysql mariadb-admin ping -h 127.0.0.1 -u root -p<DB_PASS> --silent >/dev/null 2>&1 && break
  sleep 2
done
sudo docker exec cluaiz-mysql mariadb -u root -p<DB_PASS> -e "CREATE DATABASE IF NOT EXISTS cluaiz_embed; CREATE DATABASE IF NOT EXISTS cluaiz_live;" >> "$RES/docker_mysql.log" 2>&1 || true

for i in $(seq 1 60); do
  sudo docker exec cluaiz-mongo mongosh --quiet --eval "db.runCommand({ ping: 1 })" >/dev/null 2>&1 && break
  sleep 2
done
sudo docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}' > "$RES/docker_ps.txt"
cat "$RES/docker_ps.txt" | tee -a "$RES/pipeline.log"

echo "== 4. LIVE v0.3.0 RELEASE BINARY TESTS (CORE + SPEECH + ALL DBs) ==" | tee -a "$RES/pipeline.log"
set +e
python3 -B "$R/r143_cpu_live.py" "$BIN" "$RES" "$R/home_core" "$R/home_db" "$HOME/homes/models/models" > "$RES/live_py.log" 2>&1
EC_LIVE=$?
set -e
echo "EXIT_live_py=$EC_LIVE" >> "$RES/exit_codes.txt"
echo "LIVE_PY_EXIT=$EC_LIVE" | tee -a "$RES/pipeline.log"

"$BIN" list > "$RES/models_list_after.txt" 2>&1 || true

echo "== 5. CLONE v0.3.0 SOURCE FOR RUST DB & CRATE TESTS ==" | tee -a "$RES/pipeline.log"
rm -rf "$SRC"
git clone --depth 1 --branch v0.3.0 https://github.com/cluaiz/cluaiz.git "$SRC" > "$RES/git_clone.log" 2>&1
cd "$SRC"
git rev-parse HEAD > "$RES/commit_head.txt"
cat "$RES/commit_head.txt" | tee -a "$RES/pipeline.log"

export CARGO_TARGET_DIR="$HOME/cluaiz/target"
export CLUAIZ_TEST_POSTGRES_URL="postgres://postgres:<DB_PASS>@127.0.0.1:15432/cluaiz_test"
export CLUAIZ_TEST_EMBED_POSTGRES_URL="postgres://postgres:<DB_PASS>@127.0.0.1:15432/cluaiz_embed"
export CLUAIZ_TEST_MYSQL_URL="mysql://root:<DB_PASS>@127.0.0.1:13306/cluaiz_test"
export CLUAIZ_TEST_EMBED_MYSQL_URL="mysql://root:<DB_PASS>@127.0.0.1:13306/cluaiz_embed"
export CLUAIZ_TEST_MONGODB_URL="mongodb://127.0.0.1:37017"

set +e
echo "== 6. CRATE TESTS: memory:: WITH PG/MYSQL/MONGO ==" | tee -a "$RES/pipeline.log"
cargo test --release --no-default-features -p cluaiz-agents --lib -- memory:: --nocapture > "$RES/test_memory_dbs.log" 2>&1
echo "EXIT_test_memory_dbs=$?" | tee -a "$RES/exit_codes.txt"

echo "== 7. CRATE TESTS: automation-host & api & runtime ==" | tee -a "$RES/pipeline.log"
cargo test --release --no-default-features -p cluaiz-automation-host > "$RES/test_automation_host.log" 2>&1
echo "EXIT_test_automation_host=$?" | tee -a "$RES/exit_codes.txt"

cargo test --release --no-default-features -p cluaiz-api --lib > "$RES/test_api_lib.log" 2>&1
echo "EXIT_test_api_lib=$?" | tee -a "$RES/exit_codes.txt"

cargo test --release --no-default-features -p cluaiz-runtime > "$RES/test_runtime.log" 2>&1
echo "EXIT_test_runtime=$?" | tee -a "$RES/exit_codes.txt"
set -e

echo "== 8. CLEANUP DOCKER & PACK RESULTS ==" | tee -a "$RES/pipeline.log"
sudo docker rm -f cluaiz-pg cluaiz-mysql cluaiz-mongo > /dev/null 2>&1 || true
tar -czf "$R/results_cpu.tar.gz" -C "$RES" .
ls -lh "$R/results_cpu.tar.gz" | tee -a "$RES/pipeline.log"
echo "ALL_CPU_DONE $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$RES/pipeline.log"
