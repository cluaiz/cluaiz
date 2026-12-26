#!/usr/bin/env bash
# lin-pull.sh: the two speech models for hang.py, into a home of their own
export CLUAIZ_HOME=/mnt/r186/speech-home CLUAIZ_PORT=8011 CLUAIZ_NONINTERACTIVE=1 NO_COLOR=1; mkdir -p $CLUAIZ_HOME; cd /mnt/r186
for m in whisper-base onnx-community/Kokoro-82M-v1.0-ONNX:UINT8; do timeout 900 ./came/cluaiz pull $m < /dev/null; echo "EXIT $m $?"; done
