#!/usr/bin/env bash
set -uo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export NO_COLOR=1

R="$HOME/r164"
mkdir -p "$R/scripts" "$R/out" "$R/out/t1_screenshots"

echo "=== 1. RECORD INPUTS AND COMMITS ===" | tee "$R/out/t1_pipeline.log"
df -h / | tee -a "$R/out/t1_pipeline.log"
{
  echo "cluaiz_app_head=$(git -C "$R/cluaiz-app" rev-parse HEAD 2>/dev/null || echo pending)"
  echo "r163_engine_head=$(git -C "$HOME/r163/engine" rev-parse HEAD)"
  echo "r163_tools_head=$(git -C "$HOME/r163/tools" rev-parse HEAD)"
} > "$R/out/commit.txt"

{
  echo "=== BINARY & TOOL SHA256 ==="
  sha256sum "$HOME/r163/engine/target/debug/cluaiz"
  find "$HOME/r163/tools/plugins" -maxdepth 5 -name '*.wasm' -type f | sort | xargs -r sha256sum
  sha256sum /usr/local/bin/agent-browser "$HOME/r163/node22/bin/node" /home/<user>/.agent-browser/browsers/chrome-159.0.8154.112/chrome
  echo "=== DOCKER DBS ==="
  sudo docker ps --format '{{.Names}} {{.Status}} {{.Ports}}'
  echo "=== CHROME HEADLESS TEST ==="
  /home/<user>/.agent-browser/browsers/chrome-159.0.8154.112/chrome --version 2>&1 || true
} > "$R/out/inputs.txt" 2>&1

echo "=== 2. UNPACK APP BUNDLE & NPM CI ===" | tee -a "$R/out/t1_pipeline.log"
rm -rf "$R/cluaiz-app"
git clone --depth 5 https://github.com/cluaiz/cluaiz-app.git "$R/cluaiz-app" >> "$R/out/t1_pipeline.log" 2>&1
cd "$R/cluaiz-app"
git fetch "$R/app_inc.bundle" HEAD >> "$R/out/t1_pipeline.log" 2>&1
git checkout -B main FETCH_HEAD >> "$R/out/t1_pipeline.log" 2>&1
{
  echo "cluaiz_app_head=$(git rev-parse HEAD)"
  echo "r163_engine_head=$(git -C "$HOME/r163/engine" rev-parse HEAD)"
  echo "r163_tools_head=$(git -C "$HOME/r163/tools" rev-parse HEAD)"
} > "$R/out/commit.txt"

ln -sfn "$HOME/r163/tools" "$R/cluaiz-tools"
cp -f "$R/automation-web-nodes-browser.cjs" "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs"
sed -i 's/\r$//' "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs"

echo "Running npm ci..." | tee -a "$R/out/t1_pipeline.log"
set +e
npm ci --no-audit --no-fund > "$R/out/npm_ci.log" 2>&1
EC_NPM=$?
set -e
echo "NPM_CI_EXIT=$EC_NPM" | tee -a "$R/out/t1_pipeline.log"
if [ "$EC_NPM" -ne 0 ]; then
  echo "NPM_CI_FAILED (lockfile mismatch recorded in npm_ci.log); installing without touching lockfile to continue T1 UI check..." | tee -a "$R/out/t1_pipeline.log"
  npm install --no-package-lock --no-audit --no-fund > "$R/out/npm_install_fallback.log" 2>&1
  echo "NPM_INSTALL_FALLBACK_EXIT=$?" | tee -a "$R/out/t1_pipeline.log"
  git status --short | tee -a "$R/out/t1_pipeline.log"
fi

export CLUAIZ_ACCEPTANCE_EXE="$HOME/r163/engine/target/debug/cluaiz"

echo "=== 3. T1 LITERAL (UNMODIFIED SCRIPT) ===" | tee -a "$R/out/t1_pipeline.log"
set +e
node "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs" > "$R/out/t1_literal.log" 2>&1
EC_T1_LIT=$?
set -e
echo "T1_LITERAL_EXIT=$EC_T1_LIT" | tee -a "$R/out/t1_pipeline.log"
tail -n 20 "$R/out/t1_literal.log" | tee -a "$R/out/t1_pipeline.log"

echo "=== 4. T1B LINUX CHROME RUNNER (NON-DESTRUCTIVE HARNESS) ===" | tee -a "$R/out/t1_pipeline.log"
python3 - <<'PY'
from pathlib import Path
src = Path("/home/<user>/r164/cluaiz-app/.agent/automation-web-nodes-browser.cjs").read_text()
old = "chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', ['--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',"
new = "chrome = spawn('/home/<user>/.agent-browser/browsers/chrome-159.0.8154.112/chrome', ['--headless', '--disable-gpu', '--no-sandbox', '--disable-dev-shm-usage', '--no-first-run', '--no-default-browser-check',"
assert old in src, "Expected chrome spawn line not found"
out = Path("/home/<user>/r164/cluaiz-app/.agent/automation-web-nodes-browser-linux.cjs")
out.write_text(src.replace(old, new, 1))
PY

set +e
node "$R/cluaiz-app/.agent/automation-web-nodes-browser-linux.cjs" > "$R/out/t1_linux.log" 2>&1
EC_T1_LIN=$?
set -e
echo "T1_LINUX_EXIT=$EC_T1_LIN" | tee -a "$R/out/t1_pipeline.log"
if [ -d "$R/cluaiz-app/.agent/automation-web-nodes-proof" ]; then
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/results.json" "$R/out/t1_results.json" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/engine.log" "$R/out/t1_engine.log" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/"*.png "$R/out/t1_screenshots/" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/webnodes.yaml" "$R/out/t1_webnodes.yaml" 2>/dev/null || true
fi
tail -n 20 "$R/out/t1_linux.log" | tee -a "$R/out/t1_pipeline.log"
echo "T1_STAGE_DONE $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$R/out/t1_pipeline.log"
