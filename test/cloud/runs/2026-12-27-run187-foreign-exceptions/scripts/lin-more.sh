#!/usr/bin/env bash
# lin-more.sh: the calls that wait, with four slots and with an embedding model
cd /mnt/r186; O=out; until [ -e $O/hang2.done ]; do sleep 5; done
CLUAIZ_HOME=/mnt/r186/speech-home CLUAIZ_PORT=8011 CLUAIZ_NONINTERACTIVE=1 NO_COLOR=1 ./fixed/cluaiz pull nomic-ai/nomic-embed-text-v1.5-GGUF:Q4_K_M < /dev/null > $O/pull-embed.log 2>&1
E=$(python3 -c "import json;print([k for k in json.load(open('speech-home/config/model_registry.json'))['installed_models'] if 'nomic' in k][0])")
for b in came fixed; do
  python3 -u throw_check.py /mnt/r186/$b throw-slots-$b qwen3.5-0.8b-gguf-Q4_K_M slots > $O/throw-slots-$b.txt 2>&1
  python3 -u throw_check.py /mnt/r186/$b throw-embed-$b $E embed > $O/throw-embed-$b.txt 2>&1
done; touch $O/more.done
