#!/usr/bin/env bash
# live.sh: d55a5fd0 (before) and 70100f32 (after), each program with its own libraries in $ROOT/before and $ROOT/after
export ROOT=/dev/shm/r189; cd $ROOT; S=run189/scripts; A=qwen3.5-0.8b-gguf-Q4_K_M; M=qwen3.5-2b-mtp-gguf-Q4_K_M
for b in before after; do
  python3 -u $S/state_check.py $ROOT/$b state-$b $A > out/state-$b.txt 2>&1
  python3 -u $S/state_check.py $ROOT/$b mtp-$b $M mtp > out/mtp-$b.txt 2>&1
  python3 -u $S/state_check.py $ROOT/$b saved-$b $A only=saved > out/saved-$b.txt 2>&1
done
