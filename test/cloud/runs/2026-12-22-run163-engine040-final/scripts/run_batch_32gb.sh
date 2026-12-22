#!/usr/bin/env bash
set -uo pipefail
export PATH="$HOME/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export CLUAIZ_NONINTERACTIVE=1
export NO_COLOR=1

R="$HOME/r163"
ENG="$R/engine"
TLS="$R/tools"
RES="$R/results"

{
  echo "=== MACHINE $(date -u +%Y-%m-%dT%H:%M:%SZ) ==="
  uname -a
  grep -E '^(PRETTY_NAME|VERSION_ID|VERSION)=' /etc/os-release
  nvidia-smi
  free -h
  df -h /
  nproc
  rustc --version
  cargo --version
  rustup target list --installed
  node --version
  npm --version
  echo "BROWSER_BIN=$(command -v agent-browser || true)"
  agent-browser --version 2>&1 || true
  sudo docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}'
} > "$R/machine.txt" 2>&1

if ! grep -q "0.41.2" "$R/machine.txt"; then
  echo "ABORT: agent-browser 0.41.2 not found"
  exit 2
fi

echo "== 1. RECONSTRUCT EXACT ENGINE & TOOLS WORKING TREES ==" | tee "$R/pipeline.log"
# Preserve prior attempt evidence if any exists before re-running
if [ -d "$RES" ]; then
  mkdir -p "$R/attempts"
  TS=$(date -u +%Y%m%dT%H%M%SZ)
  mv "$RES" "$R/attempts/$TS"
fi
# Preserve warm target directories across repo re-init if already seeded
if [ -d "$ENG/target" ]; then
  rm -rf "$R/saved_target"
  mv "$ENG/target" "$R/saved_target"
fi
for P in web-search http-request; do
  if [ -d "$TLS/plugins/$P/target" ]; then
    rm -rf "$R/saved_plugin_target_$P"
    mv "$TLS/plugins/$P/target" "$R/saved_plugin_target_$P"
  fi
done
rm -rf "$ENG" "$TLS" "$RES"
git clone "$HOME/r142/src" "$ENG" > "$R/git_setup.log" 2>&1
cd "$ENG"
git fetch "$R/engine_inc.bundle" HEAD >> "$R/git_setup.log" 2>&1
git checkout -B main FETCH_HEAD >> "$R/git_setup.log" 2>&1

# Copy submodule + its .git/modules metadata from ~/r142/src cleanly
if [ -d "$HOME/r142/src/.git/modules" ]; then
  cp -a "$HOME/r142/src/.git/modules" "$ENG/.git/"
fi
rm -rf "$ENG/engine/llama/llama.cpp"
cp -a "$HOME/r142/src/engine/llama/llama.cpp" "$ENG/engine/llama/llama.cpp"
tar -xzf "$R/engine_dirty.tar.gz" -C "$ENG"

git clone "$R/tools.bundle" "$TLS" >> "$R/git_setup.log" 2>&1
cd "$TLS"
git checkout -B main HEAD >> "$R/git_setup.log" 2>&1
tar -xzf "$R/tools_dirty.tar.gz" -C "$TLS"

# Ensure Linux LF line endings across all transferred dirty source/script files
python3 - "$ENG" "$TLS" <<'PY'
import pathlib, sys
exts = {'.rs', '.toml', '.lock', '.cjs', '.js', '.sh', '.json', '.md', '.ps1', '.yaml', '.yml'}
for root in map(pathlib.Path, sys.argv[1:]):
    for p in root.rglob('*'):
        if '.git' in p.parts or 'target' in p.parts or not p.is_file():
            continue
        if p.suffix in exts:
            b = p.read_bytes()
            if b'\r\n' in b:
                p.write_bytes(b.replace(b'\r\n', b'\n'))
PY

# Verify git status/diff/submodule work cleanly before prepare-and-check.sh
git -C "$ENG" status --short > /dev/null
git -C "$ENG" diff --binary HEAD | sha256sum >> "$R/git_setup.log"

echo "== 2. VERIFY 100% LF SOURCE HASH MATCH WITH WORKSPACE ==" | tee -a "$R/pipeline.log"
node "$ENG/test/cloud/remote/web_api040/sources.cjs" "$ENG" "$TLS" "$R/remote-source-hashes.json" >> "$R/pipeline.log" 2>&1
if ! python3 -c "import json,sys; a=json.load(open(sys.argv[1])); b=json.load(open(sys.argv[2])); sys.exit(0 if a==b else 1)" "$R/local-source-hashes-lf.json" "$R/remote-source-hashes.json"; then
  echo "SOURCE_HASH_MISMATCH" | tee -a "$R/pipeline.log"
  exit 2
fi
echo "SOURCE_HASHES_EXACT_MATCH=OK" | tee -a "$R/pipeline.log"

if [ -d "$R/saved_target" ]; then
  echo "== 3. RESTORE SEEDED TARGET CACHE ==" | tee -a "$R/pipeline.log"
  mv "$R/saved_target" "$ENG/target"
elif [ -d "$HOME/cluaiz/target/debug" ]; then
  echo "== 3. SEED WARM CARGO DEBUG CACHE ==" | tee -a "$R/pipeline.log"
  mkdir -p "$ENG/target"
  cp -a "$HOME/cluaiz/target/debug" "$ENG/target/"
fi
for P in web-search http-request; do
  if [ -d "$R/saved_plugin_target_$P" ]; then
    mkdir -p "$TLS/plugins/$P"
    mv "$R/saved_plugin_target_$P" "$TLS/plugins/$P/target"
  fi
done

echo "== 4. RUN OFFICIAL prepare-and-check.sh BATCH ==" | tee -a "$R/pipeline.log"
mkdir -p "$R/tmp"
export TMPDIR="$R/tmp"
export CLUAIZ_ALLOW_HEAVY_TESTS=authorized-test-vm
export QA040_MODEL_DIR="$HOME/ch/models/chat/phi-4-mini-instruct-gguf-Q4_K_M"
export QA040_MODEL="phi-4-mini-instruct-gguf-Q4_K_M"
export QA040_BROWSER_BIN="$(command -v agent-browser)"
export QA040_DB_FIXTURE_ONLY=fixture040
export QA040_POSTGRES_DSN="postgres://fixture040_ro:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_POSTGRES_WRITE_DSN="postgres://fixture040_rw:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_MYSQL_DSN="mysql://fixture040_ro:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MYSQL_WRITE_DSN="mysql://fixture040_rw:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MONGODB_DSN="mongodb://fixture040_ro:<fixture-pass>@127.0.0.1:27017/fixture040"
export QA040_MONGODB_WRITE_DSN="mongodb://fixture040_rw:<fixture-pass>@127.0.0.1:27017/fixture040"

set +e
bash "$ENG/test/cloud/remote/web_api040/prepare-and-check.sh" "$ENG" "$TLS" "$RES" > "$R/prepare.log" 2>&1
EC_BATCH=$?
set -e
echo "PREPARE_AND_CHECK_EXIT=$EC_BATCH" | tee -a "$R/pipeline.log"

if [ -d "$RES" ]; then
  tar -czf "$R/results_r163.tar.gz" -C "$RES" .
  ls -lh "$R/results_r163.tar.gz" | tee -a "$R/pipeline.log"
fi
echo "BATCH_FINISHED $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$R/pipeline.log"
