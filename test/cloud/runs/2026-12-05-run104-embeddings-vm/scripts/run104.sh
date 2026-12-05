#!/usr/bin/env bash
# Run 104 on a VM. Steps: build | stores | pull | e2e | modes | crash
# Isolated CLUAIZ_HOME under ~/homes, port 8011. Output in ~/out.
set -x
source ~/.cargo/env
cd ~/cluaiz; OUT=~/out; mkdir -p $OUT
S=~/cluaiz/test/cloud/runs/2026-12-05-run104-embeddings-vm/scripts
export CLUAIZ_BIN=~/cluaiz/target/release/cluaiz RUN_HOMES=~/homes CLUAIZ_NONINTERACTIVE=1
case "$1" in
  build)
    cargo build -p cmd --release ${FEATURES:---no-default-features} > $OUT/build.out 2>&1; echo "exit $?" >> $OUT/build.out ;;
  stores)
    export CLUAIZ_TEST_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_test
    export CLUAIZ_TEST_MYSQL_URL=mysql://cluaiz:cluaiz@127.0.0.1/cluaiz_test
    export CLUAIZ_TEST_EMBED_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_embed
    export CLUAIZ_TEST_EMBED_MYSQL_URL=mysql://cluaiz:cluaiz@127.0.0.1/cluaiz_embed
    export CLUAIZ_TEST_MONGODB_URL=mongodb://127.0.0.1:27017
    export CLUAIZ_TEST_S3_URL=s3://cluaiz-test/run104 CLUAIZ_TEST_S3_ENDPOINT=http://127.0.0.1:9000 CLUAIZ_TEST_S3_KEY=testadmin CLUAIZ_TEST_S3_SECRET=testsecret123
    cargo test -p cluaiz-agents --lib --release --no-default-features memory:: -- --nocapture > $OUT/stores.out 2>&1; echo "exit $?" >> $OUT/stores.out ;;
  pull)
    export CLUAIZ_HOME=~/homes/models; mkdir -p $CLUAIZ_HOME
    $CLUAIZ_BIN pull CompendiumLabs/bge-small-en-v1.5-gguf < /dev/null > $OUT/pull.out 2>&1
    $CLUAIZ_BIN pull second-state/All-MiniLM-L6-v2-Embedding-GGUF < /dev/null >> $OUT/pull.out 2>&1; echo "exit $?" >> $OUT/pull.out ;;
  e2e)
    cd $S && python3 e2e_embeddings.py ${BIG:-3000} > $OUT/e2e_${TAG:-files}.out 2>&1 ;;
  modes)
    cd $S
    RUN_STORAGE='{ "stores": { "pg": { "kind": "sql", "url": "postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_e2e" } }, "default": { "primary": "pg" } }' \
      python3 e2e_embeddings.py 1000 > $OUT/e2e_postgres.out 2>&1
    RUN_STORAGE='{ "stores": { "mg": { "kind": "document", "url": "mongodb://127.0.0.1:27017", "database": "cluaiz_e2e" }, "s3": { "kind": "objects", "url": "s3://cluaiz-test/e2e", "options": { "aws_endpoint": "http://127.0.0.1:9000", "aws_access_key_id": "testadmin", "aws_secret_access_key": "testsecret123", "aws_region": "us-east-1", "aws_allow_http": "true" } } }, "default": { "primary": "mg", "assets": "s3" } }' \
      python3 e2e_embeddings.py 1000 > $OUT/e2e_mongo_s3.out 2>&1 ;;
  crash)
    cd $S && python3 crash_test.py ${N:-1500} > $OUT/crash_${TAG:-vm}.out 2>&1 ;;
esac
echo "STEP_DONE $1"
