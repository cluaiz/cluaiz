#!/usr/bin/env bash
# Run 119: build 7d9381f1, switch at slots 8 and slots 1, and ladder smoke on qwen3-0.6b.
S=~/r119/scripts
for st in ${STEPS:-build switch_s8 switch_s1 ladder_smoke}; do
  echo "== $st $(date -u +%T)"
  case $st in
    switch_s8) bash $S/run119.sh switch 8 10 ;;
    switch_s1) bash $S/run119.sh switch 1 10 ;;
    *) bash $S/run119.sh $st ;;
  esac
done
echo "PIPELINE_DONE $(date -u +%T)"
