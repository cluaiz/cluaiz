#!/usr/bin/env bash
# Run 104: download two quants of unsloth/Qwen4-35B-A3B-GGUF into ~/r104/models/<quant>/
set -u
B=https://huggingface.co/unsloth/Qwen4-35B-A3B-GGUF/resolve/main
for q in UD-IQ2_XXS UD-IQ4_XS; do
  mkdir -p ~/r104/models/$q
  for n in 1 2; do
    f=Qwen4-35B-A3B-$q-0000$n-of-00002.gguf
    s=$(date +%s); curl -sSL -C - -o ~/r104/models/$q/$f "$B/$q/$f"
    echo "$q $f $(stat -c %s ~/r104/models/$q/$f) bytes $(( $(date +%s) - s )) s"
  done
done
echo DLDONE
