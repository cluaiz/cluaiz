# run.sh <base|src> <model> <repeats> [conversations] [port]: results in talk/out/<arm>-<model>.jsonl
export LD_LIBRARY_PATH=/mnt/work/voicefix/run/lib
W=/mnt/work/voicefix; H=$W/run/home-$1-$2; mkdir -p $W/talk/out $H; [ -d $H/tools ] || cp -r $W/run/talkhome/. $H/
export CLUAIZ_HOME=$H TALK_HOME=$H TALK_SERVER=http://127.0.0.1:${5:-8012}/v1 TALK_MODEL=talk/$2 TALK_IN=$W/${4:-talk/talks.json} TALK_OUT=$W/talk/out/$1-$2${TAG}.jsonl TALK_N=$3 TMPDIR=$W/tmp RUST_LOG=warn
cd $W/$([ $1 = base ] && echo base || echo src)/api; $W/run/talk-$1 --exact cep::methods::voice::hands::talk_tests::conversations --nocapture > $W/logs/run-$1-$2${TAG}.log 2>&1; tail -3 $W/logs/run-$1-$2${TAG}.log
