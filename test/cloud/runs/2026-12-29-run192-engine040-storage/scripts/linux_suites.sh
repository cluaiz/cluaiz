# the whole Linux list on the state of the patch; docs are made first
. /mnt/profile/sync.sh || exit 1
. /mnt/profile/dbs.sh
rm -f $L/suite.done; mkdir -p $CLUAIZ_HOME
run build cargo build $N -p cmd
{ CEP_DOCS_WRITE=1 cargo test $N -p cluaiz-api --test cep_docs 2>&1 | grep "^test "
python3 docs/api/cep/generate_openrpc.py --exe $CARGO_TARGET_DIR/release/cluaiz --write
python3 docs/tools/build_index.py; python3 docs/tools/check_docs.py; echo "check_docs $?"
python3 docs/api/cep/generate_openrpc.py --exe $CARGO_TARGET_DIR/release/cluaiz; echo "openrpc $?"
tar czf /mnt/profile/docs-back.tgz docs; } > $L/docs.log 2>&1
run api cargo test $N -p cluaiz-api --no-fail-fast
run llama cargo test $N -p llama-engine --no-fail-fast
run runtime cargo test $N -p cluaiz-runtime --no-fail-fast
run above cargo test $N -p cmd -p cluaiz-automation-host --no-fail-fast
run agents cargo test $N -p cluaiz-agents -p onnx-engine --no-fail-fast
run ci cargo test --release --locked -p cluaiz-core -p cluaiz-hw -p cluaiz-models -p cluaiz-plan -p cluaiz-context -p cluaiz-security -p cluaiz-media -p cluaiz-automation -p cluaiz-builder --no-fail-fast
run cep cargo test --release --locked -p cluaiz-cep -- --test-threads=1
run wave-b cargo test --manifest-path test/cep/wave_b/Cargo.toml
touch $L/suite.done; echo "EXIT done"
