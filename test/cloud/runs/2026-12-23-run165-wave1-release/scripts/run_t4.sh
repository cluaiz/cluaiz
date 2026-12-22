#!/usr/bin/env bash
# T4: the App browser script, unmodified (git-ignored laptop file; sha256 in t4/run.log), and once with a wrong Chrome path
set -uo pipefail
. "$HOME/r165/scripts/env.sh"
O="$OUT/t4"; rm -rf "$O"; mkdir -p "$O/screenshots"
mkdir -p "$R/cluaiz-app/.agent"; cp "$R/automation-web-nodes-browser.cjs" "$R/cluaiz-app/.agent/"
S="$R/cluaiz-app/.agent/automation-web-nodes-browser.cjs"; P="$R/cluaiz-app/.agent/automation-web-nodes-proof"
export CLUAIZ_ACCEPTANCE_EXE="$BIN"
ours() { pgrep -af 'cluaiz serve|vite.js|chrome-profile' | sed "s#$HOME#~#g"; }
{ sha256sum "$S" | sed "s#$HOME#~#"; echo "ps before:"; ours; } > "$O/run.log"
cd "$R/cluaiz-app"
CHROME_PATH="$CHROME_BIN" node "$S" > "$O/app_screens.log" 2>&1; ec=$?
echo "APP_SCREENS_EXIT=$ec" >> "$O/run.log"
if [ $ec -ne 0 ] && grep -q 'Chrome' "$O/app_screens.log"; then
  cp "$O/app_screens.log" "$O/app_screens_attempt1.log"
  echo "retry with CHROME_NO_SANDBOX=1 (named in the script header)" >> "$O/run.log"
  CHROME_NO_SANDBOX=1 CHROME_PATH="$CHROME_BIN" node "$S" > "$O/app_screens.log" 2>&1; echo "APP_SCREENS_EXIT=$?" >> "$O/run.log"
fi
cp "$P/results.json" "$P/engine.log" "$P/webnodes.yaml" "$O/" 2>/dev/null; cp "$P"/*.png "$O/screenshots/" 2>/dev/null
{ echo "ps after the full run:"; ours; } >> "$O/run.log"
CHROME_PATH=/nonexistent/chrome node "$S" > "$O/wrong_chrome.log" 2>&1; echo "WRONG_CHROME_EXIT=$?" >> "$O/run.log"
sleep 3
{ echo "ps after the wrong Chrome path (own processes only):"; ours; echo "LEFT_BEHIND=$(ours | wc -l)"; } >> "$O/run.log"
sed -i "s#$HOME#/home/<user>#g; s#$(id -un)#<user>#g" "$O"/*.log "$O"/*.json
