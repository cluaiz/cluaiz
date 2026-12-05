#!/usr/bin/env bash
# Run 108 on the build VM: the working tree's changes (wt.tgz) over the run 106 base, release CPU build,
# unit tests, the CEP docs written from the registry, and the end-to-end script. Output in ~/out108.
set -x
source ~/.cargo/env
OUT=~/out108; mkdir -p $OUT
cd ~/cluaiz && tar xzf ~/wt.tgz && tar xzf ~/run108_scripts.tgz
export CARGO_TARGET_DIR=~/target-b
cargo build -p cmd --release --no-default-features > $OUT/build.out 2>&1; echo "exit $?" >> $OUT/build.out
cargo test --release --no-default-features -p cluaiz-agents -p cluaiz-core --lib > $OUT/unit_agents_core.out 2>&1; echo "exit $?" >> $OUT/unit_agents_core.out
CLUAIZ_TEST_EMBED_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_embed cargo test --release --no-default-features -p cluaiz-agents --lib two_writers -- --nocapture > $OUT/two_writers_pg.out 2>&1; echo "exit $?" >> $OUT/two_writers_pg.out
cargo test --release --no-default-features -p cluaiz-api --lib > $OUT/unit_api.out 2>&1; echo "exit $?" >> $OUT/unit_api.out
CEP_DOCS_WRITE=1 cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs_write.out 2>&1; echo "exit $?" >> $OUT/cep_docs_write.out
cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs.out 2>&1; echo "exit $?" >> $OUT/cep_docs.out
git status --short docs > $OUT/docs_changed.txt
tar czf ~/docs108.tgz $(git status --short docs | awk '{print $2}')
sudo -u postgres psql -q -c "DROP DATABASE IF EXISTS cluaiz_ha" -c "CREATE DATABASE cluaiz_ha OWNER cluaiz"
CLUAIZ_BIN=~/target-b/release/cluaiz MODELS_HOME=~/homes/g6 PG_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_ha python3 test/cloud/runs/2026-12-05-run108-ops-auth/scripts/e2e_ops_auth.py > $OUT/e2e_ops_auth.out 2>&1
echo RUN108_DONE
