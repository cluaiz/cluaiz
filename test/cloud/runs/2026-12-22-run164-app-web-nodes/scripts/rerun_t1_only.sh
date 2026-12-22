#!/usr/bin/env bash
set -uo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export NO_COLOR=1
export CLUAIZ_ACCEPTANCE_EXE="$HOME/r163/engine/target/debug/cluaiz"

R="$HOME/r164"
cd "$R/cluaiz-app"
git diff --stat | tee "$R/out/t1_git_diff.log"
mkdir -p "$R/cluaiz-app/.agent" "$R/out/t1_screenshots"
cp -f "$R/automation-web-nodes-browser.cjs" "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs"
sed -i 's/\r$//' "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs"

echo "=== 3. T1 LITERAL (UNMODIFIED SCRIPT) ===" | tee "$R/out/t1_rerun.log"
set +e
node "$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs" > "$R/out/t1_literal.log" 2>&1
EC_T1_LIT=$?
set -e
echo "T1_LITERAL_EXIT=$EC_T1_LIT" | tee -a "$R/out/t1_rerun.log"
tail -n 20 "$R/out/t1_literal.log" | tee -a "$R/out/t1_rerun.log"

echo "=== 4. T1B LINUX CHROME RUNNER ===" | tee -a "$R/out/t1_rerun.log"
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
echo "T1_LINUX_EXIT=$EC_T1_LIN" | tee -a "$R/out/t1_rerun.log"
if [ -d "$R/cluaiz-app/.agent/automation-web-nodes-proof" ]; then
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/results.json" "$R/out/t1_results.json" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/engine.log" "$R/out/t1_engine.log" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/"*.png "$R/out/t1_screenshots/" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/webnodes.yaml" "$R/out/t1_webnodes.yaml" 2>/dev/null || true
fi
tail -n 25 "$R/out/t1_linux.log" | tee -a "$R/out/t1_rerun.log"
echo "T1_RERUN_DONE $(date -u +%Y-%m-%dT%H:%M:%SZ)" | tee -a "$R/out/t1_rerun.log"
