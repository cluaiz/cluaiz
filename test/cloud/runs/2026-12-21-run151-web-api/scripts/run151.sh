set -eu
source ~/.cargo/env
mkdir -p logs151/live
cp router151.py router150.py
cp http151/package.json http-request-150.json
bash router150.sh >run151-private.log 2>&1
