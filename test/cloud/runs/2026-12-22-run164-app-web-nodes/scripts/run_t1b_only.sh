#!/usr/bin/env bash
set -uo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export NO_COLOR=1
export CLUAIZ_ACCEPTANCE_EXE="$HOME/r163/engine/target/debug/cluaiz"

R="$HOME/r164"
cd "$R/cluaiz-app"
if [ ! -f "$R/cluaiz-app/packages/ui/dist/display.js" ]; then
  echo "Building workspace extension packages (npm run build:extensions)..." | tee "$R/out/t1b_status.txt"
  npm run build:extensions > "$R/out/build_extensions.log" 2>&1
  echo "BUILD_EXTENSIONS_EXIT=$?" | tee -a "$R/out/t1b_status.txt"
fi

python3 - <<'PY'
import os, signal, subprocess
me = {os.getpid(), os.getppid()}
for pat in ['vite.js', 'target/debug/cluaiz']:
    out = subprocess.run(['pgrep', '-f', pat], capture_output=True, text=True).stdout.split()
    for s in out:
        pid = int(s)
        if pid not in me:
            try: os.kill(pid, signal.SIGTERM)
            except ProcessLookupError: pass
PY
sleep 1

cd "$R/cluaiz-app"
if [ ! -f "$R/cluaiz-app/packages/ui/dist/display.js" ]; then
  echo "Building workspace extension packages (npm run build:extensions)..." | tee "$R/out/t1b_status.txt"
  npm run build:extensions > "$R/out/build_extensions.log" 2>&1
  echo "BUILD_EXTENSIONS_EXIT=$?" | tee -a "$R/out/t1b_status.txt"
fi

python3 - <<'PY'
from pathlib import Path
src = Path("/home/<user>/r164/cluaiz-app/.agent/automation-web-nodes-browser.cjs").read_text()
old_vite = "  vite = spawn(process.execPath, [path.resolve(__dirname, '../node_modules/vite/bin/vite.js'), '--host', '127.0.0.1', '--port', String(vitePort), '--strictPort'],\n    { cwd: path.resolve(__dirname, '../app'), windowsHide: true, stdio: 'ignore' });"
new_vite = "  const viteLog = fs.openSync('/home/<user>/r164/out/t1_vite.log', 'w');\n  vite = spawn(process.execPath, [path.resolve(__dirname, '../node_modules/vite/bin/vite.js'), '--host', '127.0.0.1', '--port', String(vitePort), '--strictPort'],\n    { cwd: path.resolve(__dirname, '../app'), windowsHide: true, stdio: ['ignore', viteLog, viteLog] });"
old_chr = "chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', ['--headless', '--disable-gpu', '--no-first-run', '--no-default-browser-check',"
new_chr = "chrome = spawn('/home/<user>/.agent-browser/browsers/chrome-159.0.8154.112/chrome', ['--headless', '--disable-gpu', '--no-sandbox', '--disable-dev-shm-usage', '--no-first-run', '--no-default-browser-check',"
assert old_vite in src and old_chr in src
Path("/home/<user>/r164/cluaiz-app/.agent/automation-web-nodes-browser-linux.cjs").write_text(
    src.replace(old_vite, new_vite, 1).replace(old_chr, new_chr, 1)
)
PY

set +e
node "$R/cluaiz-app/.agent/automation-web-nodes-browser-linux.cjs" > "$R/out/t1_linux.log" 2>&1
EC=$?
set -e
echo "T1_LINUX_EXIT=$EC" | tee "$R/out/t1b_status.txt"
if [ -d "$R/cluaiz-app/.agent/automation-web-nodes-proof" ]; then
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/results.json" "$R/out/t1_results.json" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/engine.log" "$R/out/t1_engine.log" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/"*.png "$R/out/t1_screenshots/" 2>/dev/null || true
  cp -a "$R/cluaiz-app/.agent/automation-web-nodes-proof/webnodes.yaml" "$R/out/t1_webnodes.yaml" 2>/dev/null || true
fi
tail -n 25 "$R/out/t1_linux.log"
echo "=== VITE LOG ==="
cat "$R/out/t1_vite.log" 2>/dev/null | tail -n 20 || true

echo "=== STARTING T2 ==="
set +e
bash "$R/scripts/run_t2.sh"
EC_T2=$?
set -e
echo "T2_WRAPPER_EXIT=$EC_T2"

