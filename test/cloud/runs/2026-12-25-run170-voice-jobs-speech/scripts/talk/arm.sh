# arm.sh <name> <cwd> <prompts dir|none> <repeats> [conversations] [exe]: conversations with the prompts given, into talk/out/arm-<name>.jsonl
export LD_LIBRARY_PATH=/mnt/work/voicefix/run/lib; W=/mnt/work/voicefix; H=$W/run/home-x-$1; mkdir -p $H; cp -r $W/run/talkhome/. $H/; rm -rf $H/prompts
[ $3 = none ] || { mkdir -p $H/prompts; cp $W/talk/v/$3/*.md $H/prompts/; }
export CLUAIZ_HOME=$H TALK_HOME=$H TALK_SERVER=http://127.0.0.1:8012/v1 TALK_MODEL=talk/gemma-4-e4b-it-gguf-Q4_K_M TALK_IN=$W/talk/v/${5:-hindi1.json} TALK_OUT=$W/talk/out/arm-$1.jsonl TALK_N=$4 TMPDIR=$W/tmp RUST_LOG=warn
cd $W/$2; $W/run/${6:-talk-src} --exact cep::methods::voice::hands::talk_tests::conversations --nocapture > $W/logs/arm-$1.log 2>&1; echo "END $1" >> $W/logs/arms.txt
