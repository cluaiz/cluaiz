# eng.sh: a server of the changed release build on port 8013 with a home of its own, then eng.py for each model
W=/mnt/work/voicefix; cd $W/sp; H=$W/run/stthome; S=/mnt/work/jobs3/run/home2/models/stt; N=whisper-hinglish-swift-INT8
if [ ! -d $H ]; then mkdir -p $H/models/stt/$N $H/config; cp -r $S/whisper-base-INT8 $S/whisper-small-INT8 $H/models/stt/; cp m/swift-int8/*.* m/swift-int8/onnx/* $H/models/stt/$N/; cp /mnt/work/voice-jobs/run/home/config/settings.json $H/config/; fi
export CLUAIZ_HOME=$H CLUAIZ_PORT=8013 CLUAIZ_NONINTERACTIVE=1 NO_COLOR=1 LD_LIBRARY_PATH=$W/rel
nohup $W/rel/cluaiz serve > $W/run/stt.log 2>&1 & P=$!
for _ in $(seq 60); do curl -sf -m 2 http://127.0.0.1:8013/health >/dev/null && break; sleep 0.5; done
curl -s http://127.0.0.1:8013/v1/models | tr '{' '\n' | grep -o '"id":"[^"]*"'
for m in ${M:-whisper-base-INT8 whisper-small-INT8 $N}; do /mnt/work/speech/py/bin/python eng.py 8013 $m ${SETS:-hi,mix,ina} ${TRY:-en,en+hi}; done
kill $P; echo ENGDONE
