#!/usr/bin/env bash
# Run 104 on the small VM (e2-medium, 2 vCPU, 4 GB): the release binary and models from the build VM
# (small.tgz), embedding defaults (mode auto = idle on a machine of at most 4 GB, small batch and rate),
# the end-to-end script with BIG messages, and the Engine's peak RSS sampled every second.
set -x
mkdir -p ~/bin ~/homes ~/out && tar xzf ~/small.tgz -C ~/homes && mv ~/homes/cluaiz ~/homes/*.so* ~/bin/ 2>/dev/null
mv ~/homes/scripts ~/s
sudo apt-get install -yq libgomp1 > /dev/null 2>&1
export CLUAIZ_BIN=~/bin/cluaiz RUN_HOMES=~/homes CLUAIZ_NONINTERACTIVE=1 LD_LIBRARY_PATH=~/bin
free -m > ~/out/small_machine.out; nproc >> ~/out/small_machine.out
( peak=0; while true; do for p in $(pgrep -x cluaiz); do r=$(awk '/VmRSS/{print $2}' /proc/$p/status 2>/dev/null); [ -n "$r" ] && [ "$r" -gt "$peak" ] && peak=$r && echo "$(date +%T) peak_rss_kb $peak" >> ~/out/small_rss.out; done; sleep 1; done ) &
MON=$!
cd ~/s && RUN_EMBEDDINGS='{"device": "cpu"}' python3 e2e_embeddings.py ${BIG:-1000} > ~/out/e2e_small.out 2>&1
python3 crash_test.py 600 > ~/out/crash_small.out 2>&1
kill $MON
echo SMALL_DONE
