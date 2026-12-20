set -eu
source "$HOME/.cargo/env"
export CLUAIZ_HOME="$PWD/capture-home148" CLUAIZ_PORT=8011
export CAPTURE="$PWD/logs148/pages.json" CARGO_TARGET_DIR="$PWD/plugin/target"
mkdir -p logs148 source148 "$CLUAIZ_HOME"
tar xzf final147.tgz -C source148
cat capture148.rs >>source148/src/test_refresh.rs
(cd source148 && cargo test --locked capture_refresh_for_scheduler) >logs148/capture.log 2>&1
(sha256sum final147.tgz ../r143/bin/cluaiz; uname -sm; nproc; free -h; grep PRETTY_NAME /etc/os-release; lscpu | grep "Model name"; rustc -V) >logs148/machine.txt
tail -5 logs148/capture.log; head -2 logs148/machine.txt
