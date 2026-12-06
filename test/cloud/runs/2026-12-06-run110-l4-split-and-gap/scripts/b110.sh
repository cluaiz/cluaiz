#!/usr/bin/env bash
# Run 110 builds on the L4: cff85662 (before the fork sync), d4d6542a (fork b13004, before the stream split),
# e3210e01 (HEAD). Each binary is kept with the libraries beside it in ~/r110/bin/<commit>/.
set -uo pipefail
R=~/r104; SRC=$R/src; OUT=~/r110; mkdir -p $OUT/bin
source ~/.cargo/env; export PATH=/usr/local/cuda/bin:$PATH CUDA_PATH=/usr/local/cuda
cd $SRC && git fetch -q ~/p2.bundle HEAD:r110 && git status --short | head -5 > $OUT/src_status.txt
for c in ${COMMITS:-e3210e01 d4d6542a cff85662}; do
  [ "$c" = v0.2.0 ] && git -C $SRC fetch -q --tags https://github.com/cluaiz/cluaiz.git
  [ -x $OUT/bin/$c/cluaiz ] && continue
  echo "== $(date -u +%FT%TZ) build $c"
  git -C $SRC checkout -q -f $c
  pin=$(git -C $SRC ls-tree HEAD engine/llama/llama.cpp | awk '{print $3}')
  git -C $SRC/engine/llama/llama.cpp checkout -q -f $pin || { git -C $SRC/engine/llama/llama.cpp fetch -q https://github.com/cluaiz/llama.cpp.git cluaiz-main && git -C $SRC/engine/llama/llama.cpp checkout -q -f $pin; }
  echo "$c fork $(git -C $SRC/engine/llama/llama.cpp log --oneline -1)"
  find $SRC/engine $SRC/api $SRC/cmd -newer $OUT -name '*.rs' -o -newer $OUT -name '*.cpp' | head -0
  # cargo compares file times; a checkout gives new times only to changed files, which is what we want
  /usr/bin/time -v cargo build -p cmd --release > $OUT/build_$c.log 2>&1; echo "exit $?" >> $OUT/build_$c.log
  tail -1 $OUT/build_$c.log
  mkdir -p $OUT/bin/$c && cp -a $SRC/target/release/cluaiz $SRC/target/release/*.so* $OUT/bin/$c/ 2>/dev/null
  du -sh $OUT/bin/$c
done
echo B110_DONE
