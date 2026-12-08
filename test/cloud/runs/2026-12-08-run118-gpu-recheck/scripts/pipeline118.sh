#!/usr/bin/env bash
# Run 118: every test step in order (after home and build). Log ~/r118/out/pipeline.log. STEPS overrides the list.
S=~/r118/scripts
Q35M=qwen3.5-2b-mtp-gguf-Q4_K_M; Q4=qwen4-35b-a3b-gguf-UD-IQ2_XXS
for st in ${STEPS:-hwtest fd soak switch ladq35m ladq4 ladq4off tools}; do
  echo "== $st $(date -u +%T)"
  case $st in
    soak) bash $S/run118.sh soak 30 ;;
    switch) bash $S/run118.sh switch 10 ;;
    ladq35m) bash $S/run118.sh ladder $Q35M q35m_mtpon CLUAIZ_MTP=on ;;
    ladq4) bash $S/run118.sh ladder $Q4 q4_mtpon CLUAIZ_MTP=on ;;
    ladq4off) bash $S/run118.sh ladder $Q4 q4_mtpoff CLUAIZ_MTP=off ;;
    *) bash $S/run118.sh $st ;;
  esac
done
echo "PIPELINE_DONE $(date -u +%T)"
