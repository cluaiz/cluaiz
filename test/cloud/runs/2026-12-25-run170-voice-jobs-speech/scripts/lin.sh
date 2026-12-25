# lin.sh: a release build of the changed sources and the suites
cd /mnt/work/voicefix; F=--no-default-features; L=logs/suites.txt; rm -rf $L logs/suites; mkdir -p logs/suites
s() { n=suites/$1; shift; ./c.sh $n.log "$@"; echo "$n $(tail -1 logs/$n.log) $(grep -h "^test result" logs/$n.log | awk '{p+=$4;f+=$6;i+=$8} END{print p" passed "f" failed "i" ignored"}')" >> $L; }
s core test --locked -p cluaiz-core --no-fail-fast
s api test --locked -p cluaiz-api $F --no-fail-fast
s agents test --locked -p cluaiz-agents --no-fail-fast
s cep test --locked -p cluaiz-cep --no-fail-fast
s onnx test --locked -p onnx-engine --lib $F --no-fail-fast
s cmd test --locked -p cmd $F --no-fail-fast
T=$PWD/target-rel s rel build --locked -p cmd --release $F
echo ALL >> $L
