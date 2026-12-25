cd /mnt/work/voicefix/sp; P=/mnt/work/speech/py/bin/python
B=/mnt/work/jobs3/run/home2/models/stt
$P b.py $B/whisper-base-INT8 hi,mix en,hi,en+hi,all
$P b.py $B/whisper-base-INT8 en,ina en,en+hi,all
$P b.py $B/whisper-small-INT8 hi,mix en,hi,en+hi,all
$P b.py $B/whisper-small-INT8 en,ina en,en+hi,all
$P b.py turbo-q4 hi,mix en,hi,en+hi,all
$P b.py turbo-q4 en,ina en,en+hi,all
TS=1 $P b.py basehindi-int8 hi,mix hi
$P b.py hindismall-int8 hi,mix hi
echo ALLDONE
