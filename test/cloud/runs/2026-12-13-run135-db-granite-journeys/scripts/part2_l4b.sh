#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
export PATH="/usr/local/cuda/bin:$PATH"
OUT="$HOME/r135/out_l4"
mkdir -p "$OUT"

echo "== MACHINE_INFO $(date -u +%T)"
{
  uname -a
  nproc
  free -h
  df -h /
  nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv,noheader
} > "$OUT/machine_l4.txt"

echo "== SYNC_SOURCE $(date -u +%T)"
cd "$HOME/cluaiz"
git reset --hard 22191db2bf00397081b2e0e6f90d7a69ed7d75f7
git clean -fd -e target/ -e target
git fetch "$HOME/r135/inc135_l4b.bundle" HEAD:refs/heads/r135-base
git checkout -f r135-base
git apply "$HOME/r135/tracked.patch"
tar -xzf "$HOME/r135/untracked.tar.gz" -C "$HOME/cluaiz"
git rev-parse HEAD > "$OUT/commit_l4.txt"
sha256sum "$HOME/r135/tracked.patch" "$HOME/r135/untracked.tar.gz" > "$OUT/source_hashes_l4.txt"

echo "== BUILD_CUDA $(date -u +%T)"
cargo build -p cmd --release > "$OUT/build_l4.log" 2>&1
B_EXIT=$?
echo "BUILD_EXIT=$B_EXIT" | tee -a "$OUT/build_l4.log"
BIN="$HOME/cluaiz/target/release/cluaiz"
if [ -f "$BIN" ]; then
  sha256sum "$BIN" > "$OUT/binary_sha256_l4.txt"
fi

echo "== CATALOGUE_CHECK $(date -u +%T)"
export CLUAIZ_HOME="$HOME/r135/home_l4"
export CLUAIZ_PORT=8011
"$BIN" list > "$OUT/cluaiz_list.txt" 2>&1 || true
"$BIN" list --help > "$OUT/cluaiz_list_help.txt" 2>&1 || true

"$BIN" serve > "$OUT/server_l4.log" 2>&1 &
SPID=$!
for i in $(seq 1 30); do
  curl -sf http://127.0.0.1:8011/health >/dev/null && break
  sleep 1
done

TOK=$(cat "$CLUAIZ_HOME/session.token" 2>/dev/null || echo "")
curl -sS -X POST http://127.0.0.1:8011/v1/cep \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $TOK" \
  -d '{"jsonrpc":"2.0","id":1,"method":"models.list","params":{}}' > "$OUT/cep_models_list.json" 2>&1 || true

"$BIN" pull granite31-3b-a800m-iq4xs > "$OUT/pull_granite_exact.txt" 2>&1 || true
echo "EXIT_pull_granite=$?" >> "$OUT/pull_granite_exact.txt"

kill "$SPID" 2>/dev/null || true
wait "$SPID" 2>/dev/null || true

echo "== PART2_PREP_DONE $(date -u +%T)"
