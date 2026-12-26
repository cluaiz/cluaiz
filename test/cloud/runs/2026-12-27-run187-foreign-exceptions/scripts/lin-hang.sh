#!/usr/bin/env bash
# lin-hang.sh: hang.py again, with a recording the speech recognition can read
cd /mnt/r186; O=out; S=qwen3.5-0.8b-gguf-Q4_K_M; until [ -e $O/openrpc.done ]; do sleep 5; done
for t in 1 2 3; do python3 -u hang.py /mnt/r186/before hang2-before-$t $S 20 > $O/hang2-before-$t.txt 2>&1; done
python3 -u hang.py /mnt/r186/fixed hang2-fixed $S 40 > $O/hang2-fixed.txt 2>&1; touch $O/hang2.done
