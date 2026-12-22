#!/usr/bin/env bash
set -euo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export TMPDIR="/home/<user>/r163/tmp"
export QA040_TOOLS="/home/<user>/r163/tools"
OUT="/home/<user>/r163/probe_out/extra"
mkdir -p "$OUT"
cd /home/<user>/r163/engine

set +e
echo "=== 1. OS_SANDBOX UNIT ==="
cargo test --locked -p cluaiz-agents --lib execution::os_sandbox > "$OUT/os_sandbox_unit.log" 2>&1
echo "OS_SANDBOX_UNIT_EXIT=$?"
tail -n 20 "$OUT/os_sandbox_unit.log"

echo "=== 2. OS_SANDBOX REAL (BWRAP) ==="
cargo test --locked -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$OUT/os_sandbox_real.log" 2>&1
echo "OS_SANDBOX_REAL_EXIT=$?"
tail -n 30 "$OUT/os_sandbox_real.log"

echo "=== 3. WEB_API040 NODE TESTS ==="
node --test test/cloud/remote/web_api040/checks.test.cjs test/cloud/remote/web_api040/batch.test.cjs test/cloud/remote/web_api040/stream.test.cjs test/cloud/remote/web_api040/connectors.test.cjs > "$OUT/node_tests.log" 2>&1
echo "NODE_TESTS_EXIT=$?"
tail -n 25 "$OUT/node_tests.log"

echo "=== 4. API OPENRPC & CEP TESTS ==="
cargo test --locked -p cluaiz-api --no-default-features --test openrpc_contract > "$OUT/openrpc.log" 2>&1
EC_ORPC=$?
echo "OPENRPC_EXIT=$EC_ORPC"
if [ "$EC_ORPC" -ne 0 ]; then
  ls api/tests/ | head -n 30
  tail -n 20 "$OUT/openrpc.log"
fi
