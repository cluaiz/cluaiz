# Sourced by every Run 165 script. Isolated home, port 8011. No keys here.
export R="$HOME/r165"
export PATH="$HOME/r163/node22/bin:$HOME/.cargo/bin:/usr/local/cuda/bin:/usr/local/bin:/usr/bin:/bin"
export LD_LIBRARY_PATH=/usr/local/cuda/lib64
export NO_COLOR=1 CLUAIZ_NONINTERACTIVE=1
export TMPDIR="$R/tmp"
export OUT="$R/out"
export BIN="$R/engine/target/release/cluaiz"
export CHROME_BIN="$HOME/.agent-browser/browsers/chrome-159.0.8154.112/chrome"
# The disk has about 5 GB free, so build folders live in memory (tmpfs) and only the results are copied out.
export SHM=/dev/shm/r165
mkdir -p "$R" "$TMPDIR" "$OUT" "$SHM"
# fixture040 databases of Run 163 (containers r163-pg, r163-mongo, r163-mysql). FIXTURE_PASS comes from the container.
fixture_env() {
  export QA040_ALLOW_HEAVY_TESTS=authorized-test-vm CLUAIZ_ALLOW_HEAVY_TESTS=authorized-test-vm QA040_DB_FIXTURE_ONLY=fixture040
  . "$R/fixture.env"
}
