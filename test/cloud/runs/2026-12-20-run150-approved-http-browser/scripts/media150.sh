set -eu
cd browser150
mkdir -p libset py
export LD_LIBRARY_PATH="$PWD/libs/usr/lib/x86_64-linux-gnu"
ldd chrome-headless-shell-linux64/chrome-headless-shell | awk '/=> \// {print $3}' | while read -r lib; do
  case "$lib" in */libc.so*|*/libm.so*|*/libpthread*|*/libdl.so*|*/librt.so*) continue;; esac
  cp -L "$lib" libset/
done
cp -L /usr/bin/python3.12 py/python3
cp -R /usr/lib/python3.12 py/
sed 's@root/"test-home"@Path("/tmp/home150")@g;s@root/"fixture.png"@log/"fixture.png"@g' ../media150.py >py/browser150.py
mkdir -p ../logs150/isolated
docker run --rm --network none --cap-drop ALL --security-opt=no-new-privileges --read-only --user "$(id -u):$(id -g)" --tmpfs /tmp:rw,exec,nosuid,nodev,size=400m -e LD_LIBRARY_PATH=/test/browser/libs/usr/lib/x86_64-linux-gnu -e HOME=/tmp -e PYTHONHOME=/runtime -e AGENT_BROWSER_ARGS=--no-sandbox -e PYTHONDONTWRITEBYTECODE=1 -v "$PWD/py/python3:/runtime/bin/python3:ro" -v "$PWD/py/python3.12:/runtime/lib/python3.12:ro" -v "$PWD/py/browser150.py:/runtime/browser150.py:ro" -v "$PWD/libset:/test/browser/libs/usr/lib/x86_64-linux-gnu:ro" -v "$PWD/chrome-headless-shell-linux64:/test/browser/chrome-headless-shell-linux64:ro" -v "$PWD/package/bin:/test/browser/package/bin:ro" -v "$PWD/../logs150/isolated:/test/logs150:rw" -w /test/browser ubuntu:24.04 /runtime/bin/python3 /runtime/browser150.py
