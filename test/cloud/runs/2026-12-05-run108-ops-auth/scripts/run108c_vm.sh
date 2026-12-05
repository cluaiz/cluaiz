#!/usr/bin/env bash
# Run 108, third pass: the outbox sends by append (two Engines on one database), CEP pages written, the
# store tests on Postgres, MariaDB, MongoDB and S3, the unit tests and the end-to-end script.
set -x
source ~/.cargo/env
OUT=~/out108c; mkdir -p $OUT
cd ~/cluaiz && tar xzf ~/wt3.tgz
export CARGO_TARGET_DIR=~/target-b
cargo build -p cmd --release --no-default-features > $OUT/build.out 2>&1; echo "exit $?" >> $OUT/build.out
CEP_DOCS_WRITE=1 cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs_write.out 2>&1
cargo test --release --no-default-features -p cluaiz-api --test cep_docs > $OUT/cep_docs.out 2>&1; echo "exit $?" >> $OUT/cep_docs.out
tar czf ~/docs108c.tgz $(git status --short docs | awk '{print $2}')
cargo test --release --no-default-features -p cluaiz-agents -p cluaiz-core --lib > $OUT/unit_agents_core.out 2>&1; echo "exit $?" >> $OUT/unit_agents_core.out
cargo test --release --no-default-features -p cluaiz-api --lib > $OUT/unit_api.out 2>&1; echo "exit $?" >> $OUT/unit_api.out
for db in cluaiz_test cluaiz_embed; do sudo -u postgres psql -q -c "DROP DATABASE IF EXISTS $db" -c "CREATE DATABASE $db OWNER cluaiz"; sudo mysql -e "DROP DATABASE IF EXISTS $db; CREATE DATABASE $db"; done
mongosh --quiet --eval 'db.getMongo().getDBNames().filter(n=>n.startsWith("cluaiz")).forEach(n=>db.getSiblingDB(n).dropDatabase())' > /dev/null 2>&1
CLUAIZ_TEST_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_test CLUAIZ_TEST_MYSQL_URL=mysql://cluaiz:cluaiz@127.0.0.1/cluaiz_test \
CLUAIZ_TEST_EMBED_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_embed CLUAIZ_TEST_EMBED_MYSQL_URL=mysql://cluaiz:cluaiz@127.0.0.1/cluaiz_embed \
CLUAIZ_TEST_MONGODB_URL=mongodb://127.0.0.1:27017 CLUAIZ_TEST_S3_URL=s3://cluaiz-test/run108 CLUAIZ_TEST_S3_ENDPOINT=http://127.0.0.1:9000 CLUAIZ_TEST_S3_KEY=testadmin CLUAIZ_TEST_S3_SECRET=testsecret123 \
  cargo test --release --no-default-features -p cluaiz-agents --lib memory:: -- --nocapture --test-threads=4 > $OUT/stores.out 2>&1; echo "exit $?" >> $OUT/stores.out
sudo -u postgres psql -q -c "DROP DATABASE IF EXISTS cluaiz_ha" -c "CREATE DATABASE cluaiz_ha OWNER cluaiz"
CLUAIZ_BIN=~/target-b/release/cluaiz MODELS_HOME=~/homes/g6 PG_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_ha python3 test/cloud/runs/2026-12-05-run108-ops-auth/scripts/e2e_ops_auth.py > $OUT/e2e_ops_auth.out 2>&1
echo RUN108C_DONE
