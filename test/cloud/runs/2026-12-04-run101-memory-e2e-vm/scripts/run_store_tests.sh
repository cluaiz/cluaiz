#!/usr/bin/env bash
# Run 101 test 1 (+ ledger scale): the memory store contract against real Postgres, MariaDB, MongoDB and MinIO.
set -x
source ~/.cargo/env; cd ~/cluaiz; OUT=~/out; mkdir -p $OUT
cp ~/ledger.rs agents/src/lifecycle/ledger.rs
export CLUAIZ_TEST_POSTGRES_URL=postgres://cluaiz:cluaiz@127.0.0.1/cluaiz_test
export CLUAIZ_TEST_MYSQL_URL=mysql://cluaiz:cluaiz@127.0.0.1/cluaiz_test
export CLUAIZ_TEST_MONGODB_URL=mongodb://127.0.0.1:27017
export CLUAIZ_TEST_S3_URL=s3://cluaiz-test/run101 CLUAIZ_TEST_S3_ENDPOINT=http://127.0.0.1:9000 CLUAIZ_TEST_S3_KEY=testadmin CLUAIZ_TEST_S3_SECRET=testsecret123
export CLUAIZ_HOME=$HOME/th; mkdir -p $CLUAIZ_HOME
cargo test -p cluaiz-agents --lib memory:: -- --nocapture > $OUT/store_contract.out 2>&1; echo "exit $?" >> $OUT/store_contract.out
cargo test -p cluaiz-agents --lib memory::store::scale -- --ignored --nocapture > $OUT/store_scale.out 2>&1; echo "exit $?" >> $OUT/store_scale.out
cargo test -p cluaiz-agents --lib lifecycle::ledger::tests::test_ledger_turn_cost_as_it_grows -- --ignored --nocapture > $OUT/ledger_scale.out 2>&1; echo "exit $?" >> $OUT/ledger_scale.out
cargo build -p cmd --release > $OUT/build.out 2>&1; echo "exit $?" >> $OUT/build.out
echo ALLDONE >> $OUT/build.out
