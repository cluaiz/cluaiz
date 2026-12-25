cd /mnt/work/voicefix/sp; P=/mnt/work/speech/py/bin/python; M=$PWD/m
$P b.py $M/swift-int8 hi,mix hi,en
$P b.py $M/swift-int8 en,ina en
$P b.py $M/swift-uint8 hi,mix hi
TS=1 $P b.py basehindi-int8 hi,mix hi
$P b.py hindismall-int8 hi,mix hi
$P b.py hindismall-int8 ina hi,en
$P b.py turbo-q4 en,ina en+hi
echo ALL2DONE
