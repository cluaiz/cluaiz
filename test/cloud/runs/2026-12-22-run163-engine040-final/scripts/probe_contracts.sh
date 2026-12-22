#!/usr/bin/env bash
set -euo pipefail
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
export TMPDIR="/home/<user>/r163/tmp"
OUT="/home/<user>/r163/probe_out/extra"
mkdir -p "$OUT"
ln -sfn /home/<user>/r163/tools /home/<user>/r163/cluaiz-tools

cd /home/<user>/r163/engine
set +e
echo "=== 1. NODE TESTS (24) ==="
QA040_TOOLS=/home/<user>/r163/cluaiz-tools node --test \
  test/cloud/remote/web_api040/checks.test.cjs \
  test/cloud/remote/web_api040/batch.test.cjs \
  test/cloud/remote/web_api040/stream.test.cjs \
  test/cloud/remote/web_api040/connectors.test.cjs > "$OUT/node_tests_all.log" 2>&1
echo "NODE_ALL_EXIT=$?"
tail -n 15 "$OUT/node_tests_all.log"

echo "=== 2. CEP_CONTRACT + CEP_DOCS ==="
cargo test --locked -p cluaiz-api --no-default-features --test cep_contract --test cep_docs > "$OUT/cep_contracts.log" 2>&1
echo "CEP_CONTRACT_EXIT=$?"
tail -n 30 "$OUT/cep_contracts.log"

echo "=== 3. BROWSER MATRIX SUMMARY ==="
python3 -c 'import json; d=json.load(open("/home/<user>/r163/probe_out/browser/matrix.json")); print("MATRIX_RESULTS:", d["results"]); print("TOTAL_HITS:", len(d["hits"]))'
set -e
