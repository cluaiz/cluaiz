#!/usr/bin/env bash
# Run 87: Engine 0.2.0 on a fresh 16 GB L4 VM, end to end: the one-command install (GPU packs chosen by
# install.sh), every chat model, speech round trip (ONNX on CUDA), embeddings, GGUF speech, mixed
# rounds (release_tests.sh + checks.py), then Automation (flows_check.sh). Results in ~/results.
cd "$(dirname "$0")"
CLUAIZ_APP=0 bash ./release_tests.sh 0.2.0 5
bash ./flows_check.sh
nvidia-smi > "$HOME/results/nvidia_smi_end.txt" 2>&1
ls -la "$HOME/.cluaiz/bin" "$HOME/.cluaiz/packs" > "$HOME/results/install_layout.txt" 2>&1
cat "$HOME"/.cluaiz/packs/*.txt > "$HOME/results/pack_records.txt" 2>&1
echo "== run87 done" | tee "$HOME/results/DONE"
