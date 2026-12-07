#!/usr/bin/env bash
# Run 115: the whole sequence on the VM, one step after the other; progress in ~/r115/out/pipeline.log.
R=~/r115; P=$R/out/pipeline.log
run() { echo "== $(date -u +%T) start $*" >> $P; bash $R/scripts/run115.sh "$@" >> $P 2>&1; }
for step in ${STEPS:-tools edge golden ladq3 ladq4 soak}; do
  case $step in
    tools) run tools ;;
    edge) run edge ;;
    golden) run golden qwen3-0.6b-gguf-Q4_K_M q3; run golden qwen4-35b-a3b-gguf-UD-IQ2_XXS q4 ;;
    ladq3) run ladders qwen3-0.6b-gguf-Q4_K_M q3 2 ;;
    ladq4) run ladders qwen4-35b-a3b-gguf-UD-IQ2_XXS q4 1 ;;
    soak) run soak 45 ;;
    switch) run switch 8; run switch 1 ;;
    edgefix) run edgefix ;;
    fdrepro) run fdrepro ;;
    fd2) run fd2 ;;
    fd3) run fd3 8; run fd3 1 ;;
    fd4) run fd4 ;;
    soakhi) ( ulimit -n 65536; run soak 45 soak_mixed_ulimit65536 ) ;;
    soakct) KINDS=chat,tool run soak 45 soak_chat_tools ;;
    goldenmtpoff) LENV=CLUAIZ_MTP=off run golden qwen4-35b-a3b-gguf-UD-IQ2_XXS q4mtpoff ;;
    mtpoff) for c in "8 2048" "32 2048"; do set -- $c; LENV=CLUAIZ_MTP=off run ladder qwen4-35b-a3b-gguf-UD-IQ2_XXS q4mtpoff_s$1_c$2 $1 $2 1,2,4,8,16,32,64,100 1; done ;;
    switchmoe) run switchmoe a; run switchmoe b; run switchmoe c ;;
  esac
done
echo "PIPELINE_DONE $(date -u +%T)" >> $P
