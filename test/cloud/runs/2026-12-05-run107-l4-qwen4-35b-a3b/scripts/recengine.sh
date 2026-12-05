#!/usr/bin/env bash
# Start a fresh `cluaiz serve` for one App recording take: new home from <base>, think_mode Off, port 8011.
# Usage: recengine.sh <name> <base home> <model id> [hog]   (hog: 8 GB VRAM left and a 12 GB RAM cgroup, as run 89)
set -u
name=$1 base=$2 id=$3 hog=${4:-}
sudo systemctl stop recfull rec_full rec_ssd hog107 2>/dev/null; pkill -f "cluaiz -vv serve"; sleep 3
H=~/r104/homesRec/$name; rm -rf $H; mkdir -p $H; cp -a $base/config $H/; ln -s $base/models $H/models
E="env -i HOME=$HOME PATH=/usr/bin:/bin CLUAIZ_HOME=$H CLUAIZ_PORT=8011 CLUAIZ_HOST=127.0.0.1 CLUAIZ_NONINTERACTIVE=1"
$E ~/r104/src/target/release/cluaiz config set optimization.think_mode Off
sync; echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null
if [ -n "$hog" ]; then
  sudo systemd-run --unit=hog107 --uid=$USER python3 ~/r104/src/test/cloud/remote/vram_hog.py 0 8 30000; sleep 20
  sudo systemd-run --unit=rec_$name --uid=$USER -p MemoryMax=12288M -p MemorySwapMax=0 bash -c "$E CLUAIZ_MTP=off ~/r104/src/target/release/cluaiz -vv serve > ~/r104/out/rec_$name.server.log 2>&1"
else
  sudo systemd-run --unit=rec_$name --uid=$USER bash -c "$E ~/r104/src/target/release/cluaiz -vv serve > ~/r104/out/rec_$name.server.log 2>&1"
fi
for _ in $(seq 1 120); do curl -sf -m 2 -o /dev/null http://127.0.0.1:8011/health && break; sleep 1; done
python3 ~/r104/src/test/cloud/remote/ssd_prefetch/cep_load.py 8011 $id | cut -c1-100
nvidia-smi --query-gpu=memory.used --format=csv,noheader
