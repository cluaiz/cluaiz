#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env

OUT="$HOME/r141/out"
SRC="$HOME/r141/src"
mkdir -p "$OUT" "$HOME/r141/scripts"

echo "== 0. CLEAN COMMITTED r139 TO FREE DISK ==" | tee "$OUT/pipeline.log"
rm -rf "$HOME/r139"
df -h / > "$OUT/disk_before.txt" 2>&1

echo "== 1. MACHINE & UBUNTU BWRAP PROBE ==" | tee -a "$OUT/pipeline.log"
{
  uname -a
  cat /etc/os-release
  nproc
  free -h
  df -h /
  bwrap --version 2>&1 || true
} > "$OUT/machine.txt" 2>&1

{
  id
  cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>&1 || true
  cat /proc/sys/kernel/unprivileged_userns_clone 2>&1 || true
  bwrap --unshare-user --ro-bind / / true 2>&1
  echo "BWRAP_EXIT=$?"
} > "$OUT/bwrap_probe.txt" 2>&1

echo "== 2. EXTRACT ARCHIVE ded35623 & CRLF CHECK ==" | tee -a "$OUT/pipeline.log"
rm -rf "$SRC"
mkdir -p "$SRC"
sha256sum "$HOME/r141/cluaiz-ded35623.tar.gz" > "$OUT/archive_sha256.txt"
tar -xzf "$HOME/r141/cluaiz-ded35623.tar.gz" -C "$SRC"
cd "$SRC"

CRLF_FILES=$(grep -rlI $'\r' --include='*.rs' --include='*.sh' --include='*.py' --include='*.md' . || true)
{
  echo "ARCHIVE_COMMIT=$(cat "$HOME/r141/commit.txt" 2>/dev/null || echo unknown)"
  echo "CRLF_FILES_COUNT=$(printf '%s\n' "$CRLF_FILES" | sed '/^$/d' | wc -l)"
  printf '%s\n' "$CRLF_FILES"
} > "$OUT/crlf_check.txt"
if [ -n "$CRLF_FILES" ]; then
  echo "CRLF_DETECTED_STOPPING" | tee -a "$OUT/pipeline.log"
  exit 2
fi

if [ -d "$HOME/cluaiz/.git/modules/engine/llama/llama.cpp" ]; then
  git clone -q --local "$HOME/cluaiz/.git/modules/engine/llama/llama.cpp" "$SRC/engine/llama/llama.cpp" 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" config --bool core.bare false 2>/dev/null || true
  git -C "$SRC/engine/llama/llama.cpp" checkout -q -f 066fed9d2b6d6db466bc786a8e9ebe3db9f16bc5 2>/dev/null || true
fi
echo "SUBMODULE_HEAD=$(git -C engine/llama/llama.cpp rev-parse HEAD 2>&1 || true)" >> "$OUT/archive_sha256.txt"

echo "== 3. CPU RELEASE BUILD ==" | tee -a "$OUT/pipeline.log"
export CARGO_TARGET_DIR="$HOME/cluaiz/target"
cargo build -p cmd --release --no-default-features > "$OUT/build.log" 2>&1
BUILD_EXIT=$?
echo "BUILD_EXIT=$BUILD_EXIT" | tee -a "$OUT/build.log"
BIN="$CARGO_TARGET_DIR/release/cluaiz"
sha256sum "$BIN" > "$OUT/bin_sha256.txt" 2>&1
echo "EXIT_build=$BUILD_EXIT" > "$OUT/exit_codes.txt"
if [ "$BUILD_EXIT" -ne 0 ]; then
  echo "CPU_BUILD_FAILED" | tee -a "$OUT/pipeline.log"
  exit "$BUILD_EXIT"
fi

echo "== 4. CRATE TESTS (agents, os_sandbox_real, automation-host, runtime) ==" | tee -a "$OUT/pipeline.log"
cargo test -p cluaiz-agents --release > "$OUT/test_cluaiz_agents.log" 2>&1
echo "EXIT_agents=$?" >> "$OUT/exit_codes.txt"

cargo test -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$OUT/test_os_sandbox_real.log" 2>&1
echo "EXIT_os_sandbox_real=$?" >> "$OUT/exit_codes.txt"

cargo test -p cluaiz-automation-host --release > "$OUT/test_automation_host.log" 2>&1
echo "EXIT_automation_host=$?" >> "$OUT/exit_codes.txt"

cargo test -p cluaiz-runtime --no-default-features > "$OUT/test_cluaiz_runtime.log" 2>&1
echo "EXIT_runtime=$?" >> "$OUT/exit_codes.txt"

echo "== 5. PULL QWEN3 1.7B & CONTEXT OVERLAP ==" | tee -a "$OUT/pipeline.log"
HOME_CPU="$HOME/r141/home_cpu"
rm -rf "$HOME_CPU"
mkdir -p "$HOME_CPU"
{
  CLUAIZ_HOME="$HOME_CPU" CLUAIZ_NONINTERACTIVE=1 "$BIN" pull Qwen/Qwen3-1.7B-GGUF:Q8_0
  ls -la "$HOME_CPU/models/chat"
} > "$OUT/pull_qwen3_1.7b.log" 2>&1
echo "EXIT_pull_qwen3_1.7b=$?" >> "$OUT/exit_codes.txt"

MODEL_ID=$(ls -1 "$HOME_CPU/models/chat" | grep -i qwen3 | grep -i 1.7b | head -n1 || true)
echo "CPU_OVERLAP_MODEL_ID=${MODEL_ID:-MISSING}" > "$OUT/cpu_overlap_meta.txt"

python3 -B "$SRC/test/cep/test_context_overlap.py" > "$OUT/test_context_overlap_unit.log" 2>&1
echo "EXIT_test_context_overlap_unit=$?" >> "$OUT/exit_codes.txt"

if [ -n "${MODEL_ID:-}" ]; then
  CLUAIZ_HOME="$HOME_CPU" CLUAIZ_PORT=8011 "$BIN" -vv serve > "$OUT/cpu_overlap_server.log" 2>&1 &
  SPID=$!
  for _ in $(seq 1 60); do
    curl -sf -m 2 http://127.0.0.1:8011/health > /dev/null && [ -f "$HOME_CPU/session.token" ] && break
    sleep 0.5
  done
  CLUAIZ_HOME="$HOME_CPU" python3 -B "$SRC/test/cep/context_overlap.py" "$MODEL_ID" > "$OUT/cpu_context_overlap.json" 2> "$OUT/cpu_context_overlap.err"
  OV_EXIT=$?
  echo "EXIT_cpu_context_overlap=$OV_EXIT" >> "$OUT/exit_codes.txt"
  kill -TERM "$SPID" 2>/dev/null || true
  wait "$SPID" 2>/dev/null || true
else
  echo "EXIT_cpu_context_overlap=BLOCKED_NO_MODEL" >> "$OUT/exit_codes.txt"
fi

echo "== 6. FULL BETA REGRESSION (TOOLS, MEMORY, WORKSPACE, SQLITE) ==" | tee -a "$OUT/pipeline.log"
HOME_BETA="$HOME/r141/home_beta"
rm -rf "$HOME_BETA"
mkdir -p "$HOME_BETA/models/chat"
for d in "$HOME/homes/models/models/chat/"*; do
  [ -d "$d" ] && ln -s "$d" "$HOME_BETA/models/chat/$(basename "$d")"
done
if [ -d "$HOME_CPU/models/chat/$MODEL_ID" ]; then
  ln -s "$HOME_CPU/models/chat/$MODEL_ID" "$HOME_BETA/models/chat/$MODEL_ID"
fi

python3 -u "$HOME/r141/scripts/r104_beta_sqlite.py" "$BIN" "$OUT" "$HOME_BETA" > "$OUT/beta_regression_run.log" 2>&1
echo "EXIT_beta_regression=$?" >> "$OUT/exit_codes.txt"

df -h / > "$OUT/disk_after.txt" 2>&1
echo "R104_RUN141_COMPLETE" | tee -a "$OUT/pipeline.log"
