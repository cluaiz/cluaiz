#!/usr/bin/env bash
# Run 108, second pass after fixes (backup file name, CEP page bodies, the two-Engine wait).
set -x
source ~/.cargo/env
OUT=~/out108b; mkdir -p $OUT
cd ~/cluaiz && tar xzf ~/wt2.tgz
export CARGO_TARGET_DIR=~/target-b
cargo build -p cmd --release --no-default-features > $OUT/build.out 2>&1; echo "exit $?" >> $OUT/build.out
cargo test --release --no-default-features -p cluaiz-agents -p cluaiz-core --lib > $OUT/unit_agents_core.out 2>&1; echo "exit $?" >> $OUT/unit_agents_core.out
for i in 1 2 3; do cargo test --release --no-default-features -p cluaiz-agents --lib outbox_store_conformance 2>&1 | grep "test result" >> $OUT/outbox_repeat.out; done
cargo test --release --no-default-features -p cluaiz-api --lib > $OUT/unit_api.out 2>&1; echo "exit $?" >> $OUT/unit_api.out
cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs.out 2>&1; echo "exit $?" >> $OUT/cep_docs.out
sudo -u postgres psql -q -c "DROP DATABASE IF EXISTS cluaiz_ha" -c "CREATE DATABASE cluaiz_ha OWNER cluaiz"
CLUAIZ_BIN=~/target-b/release/cluaiz MODELS_HOME=~/homes/g6 PG_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_ha python3 test/cloud/runs/2026-12-05-run108-ops-auth/scripts/e2e_ops_auth.py > $OUT/e2e_ops_auth.out 2>&1
echo RUN108B_DONE
