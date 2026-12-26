#!/usr/bin/env bash
# lin-live.sh: real models. before = 96dc2e84 (main), came = 88842b63 (the branch as it came), fixed = with the two commits of this run
cd /mnt/r186; O=out; S=qwen3.5-0.8b-gguf-Q4_K_M; M=qwen3.5-2b-gguf-Q4_K_M; T=qwen3.5-2b-mtp-gguf-Q4_K_M
[ -e speech-home/config/model_registry.json ] || bash lin-pull.sh > $O/pull.log 2>&1
for b in before came fixed; do python3 -u throw_check.py /mnt/r186/$b throw-$b $S > $O/throw-$b.txt 2>&1; done; touch $O/live1.done
for b in came fixed; do python3 -u throw_check.py /mnt/r186/$b throw-mtp-$b $T mtp > $O/throw-mtp-$b.txt 2>&1; done
until [ -e $O/tests.done ]; do sleep 5; done   # the machine is quiet from here on: a wait is no matter of load
python3 -u hang.py /mnt/r186/before hang-before $S 20 > $O/hang-before.txt 2>&1
python3 -u hang.py /mnt/r186/fixed hang-fixed $S 20 > $O/hang-fixed.txt 2>&1; touch $O/live2.done
python3 -u check.py /mnt/r186/before grammar-before $M open:3,dead2:2 > $O/grammar-before.txt 2>&1
python3 -u check.py /mnt/r186/fixed grammar-fixed $M open:10,openstream:3,dead2:3,endtoken:4,normal:5,budget:5,chat:3,nothink:3,turns:3,result:3 > $O/grammar-fixed.txt 2>&1
python3 -u check.py /mnt/r186/fixed slots-fixed $M open:5,nothink:5,dead2:5,openstream:5,normal:5,turns:5,open:5,nothink:5 4 > $O/slots-fixed.txt 2>&1
touch $O/live3.done
