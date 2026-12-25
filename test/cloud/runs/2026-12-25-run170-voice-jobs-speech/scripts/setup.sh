W=/mnt/work/voicefix; cd $W
[ -d src ] || { git clone -q --shared --no-checkout /mnt/work/ready/src src; cd src; git fetch -q /mnt/work/ready/clean HEAD; git checkout -q --detach 0a2e18def454946929b63c615e3d112bd8845d51; rm -rf engine/llama/llama.cpp; cp -a /mnt/work/ready/src/engine/llama/llama.cpp engine/llama/llama.cpp; cd ..; }
git -C src log --oneline -1; git -C src status --short | head
mkdir -p testhome tmp logs run
cat > c.sh <<'X'
#!/bin/bash
# c.sh <log> <cargo args>
W=/mnt/work/voicefix; source ~/.cargo/env; cd ${SRC:-$W/src}; log=$W/logs/$1; mkdir -p $(dirname $log); shift
export TMPDIR=$W/tmp CARGO_TARGET_DIR=${T:-$W/target} CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TERM_COLOR=never CLUAIZ_HOME=$W/testhome
( time cargo "$@" ) > $log 2>&1; echo "EXIT $?" >> $log
X
chmod +x c.sh
./c.sh base-test-build.log test -p cluaiz-api --no-default-features --lib --no-run
tail -5 logs/base-test-build.log; echo SETUPDONE
