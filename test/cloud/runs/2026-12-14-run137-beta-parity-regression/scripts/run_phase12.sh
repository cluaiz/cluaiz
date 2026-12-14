#!/usr/bin/env bash
set -uo pipefail
source ~/.cargo/env
OUT="$HOME/r137/out"
BIN="$HOME/cluaiz/target/release/cluaiz"
MODELS="$HOME/homes/models/models"
cd "$HOME/cluaiz"

echo "== PHASE1_LIVE_PARITY $(date -u +%T)"
sed -i 's/\r$//' "$HOME/r137/scripts/phase1_parity.py" "$HOME/r137/scripts/phase2_regression.py"
python3 -I "$HOME/r137/scripts/phase1_parity.py" "$BIN" "$OUT" "$MODELS" > "$OUT/p1_live.log" 2>&1
echo "EXIT_phase1_live=$?" | tee -a "$OUT/p1_live.log"

echo "== PHASE2_REGRESSION $(date -u +%T)"
python3 -I "$HOME/r137/scripts/phase2_regression.py" "$BIN" "$OUT" "$MODELS" > "$OUT/p2_live.log" 2>&1
echo "EXIT_phase2_live=$?" | tee -a "$OUT/p2_live.log"

echo "== EXTRA_RUST_SUITES $(date -u +%T)"
cargo test --release --no-default-features -p cluaiz-api --test cep_docs -- --nocapture > "$OUT/test_cep_docs.log" 2>&1
echo "EXIT_cep_docs=$?" >> "$OUT/test_summary.txt"
cargo test --release --no-default-features -p cluaiz-agents --tests -- --nocapture > "$OUT/test_agents_integration.log" 2>&1
echo "EXIT_agents_integration=$?" >> "$OUT/test_summary.txt"
cargo test --release --no-default-features -p cluaiz-agents --test os_sandbox_real -- --ignored --nocapture > "$OUT/test_os_sandbox.log" 2>&1
echo "EXIT_os_sandbox=$?" >> "$OUT/test_summary.txt"
cargo test --release --no-default-features -p onnx-engine -- --nocapture > "$OUT/test_onnx_engine.log" 2>&1
echo "EXIT_onnx_engine=$?" >> "$OUT/test_summary.txt"

echo "== PHASE12_DONE $(date -u +%T)"
