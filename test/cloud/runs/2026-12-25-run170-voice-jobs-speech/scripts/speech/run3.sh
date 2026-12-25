# run3.sh: after run2: the Hinglish fine-tune of large-v3-turbo, and turbo INT8 for its time
cd /mnt/work/voicefix/sp; P=/mnt/work/speech/py/bin/python; while kill -0 75864 2>/dev/null; do sleep 3; done
$P b.py /mnt/work/speech/m/apex-int8 hi,mix hi
$P b.py /mnt/work/speech/m/apex-int8 ina en
echo ALL3DONE
