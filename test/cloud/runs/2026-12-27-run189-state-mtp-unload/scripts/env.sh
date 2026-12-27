. ~/.cargo/env; W=/dev/shm/r189
export CARGO_HOME=$W/cargo CARGO_TARGET_DIR=$W/target CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_TERM_COLOR=never TMPDIR=$W/tmp CLUAIZ_HOME=$W/unit-home CLUAIZ_PORT=8011
N="--release --locked --no-default-features"
mkdir -p $CLUAIZ_HOME $CARGO_HOME; cd $W/src
run() { local n=$1; shift; "$@" > $W/out/$n.log 2>&1; echo "EXIT $?" >> $W/out/$n.log; tail -1 $W/out/$n.log; }
