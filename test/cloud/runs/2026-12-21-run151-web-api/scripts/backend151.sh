set -eu
cd engine145
exe=$(find target -type f -name 'router150-*' -executable | head -1)
test -n "$exe"
dir=$(dirname "$exe")
find target -name 'libggml-cpu*.so' -print >../backend151-libs.txt
while IFS= read -r file; do
  test "$(dirname "$file")" = "$dir" || cp -p "$file" "$dir/"
done <../backend151-libs.txt
test -n "$(find "$dir" -name 'libggml-cpu*.so' -print -quit)"
cd ..
source ~/.cargo/env
bash router150.sh >router151-private.log 2>&1
