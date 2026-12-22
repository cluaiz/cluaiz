#!/usr/bin/env bash
set -euo pipefail
export PATH="/home/<user>/r163/node22/bin:$PATH"
export TMPDIR="/home/<user>/r163/tmp"
export CLUAIZ_ALLOW_HEAVY_TESTS="authorized-test-vm"
export QA040_DB_FIXTURE_ONLY="fixture040"
export QA040_POSTGRES_DSN="postgres://fixture040_ro:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_POSTGRES_WRITE_DSN="postgres://fixture040_rw:<fixture-pass>@127.0.0.1:15432/fixture040"
export QA040_MYSQL_DSN="mysql://fixture040_ro:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MYSQL_WRITE_DSN="mysql://fixture040_rw:<fixture-pass>@127.0.0.1:13306/fixture040"
export QA040_MONGODB_DSN="mongodb://fixture040_ro:<fixture-pass>@127.0.0.1:27017/fixture040"
export QA040_MONGODB_WRITE_DSN="mongodb://fixture040_rw:<fixture-pass>@127.0.0.1:27017/fixture040"
export CLUAIZ_PORT="8011"
export CLUAIZ_HOME=$(ls -dt /home/<user>/r163/tmp/cluaiz-web040.* | head -n 1)

echo "=== HTTPBINGO AS-IS ==="
curl -sS -i 'https://httpbingo.org/base64/PHRpdGxlPlN5bnRoZXRpYyByZWZ1bmQgcG9saWN5PC90aXRsZT48cD5VbnVzZWQgZml4dHVyZSBvcmRlcnMgY2FuIGJlIHJlZnVuZGVkIHdpdGhpbiAzMCBkYXlzLjwvcD4?content-type=text%2Fhtml' | head -n 20 || true

echo "=== HTTPBINGO PADDED ==="
curl -sS -i 'https://httpbingo.org/base64/PGgxPkhlbGxvPC9oMT4=?content-type=text%2Fhtml' | head -n 20 || true

echo "=== HTTPBINGO NO-QS ==="
curl -sS -i 'https://httpbingo.org/base64/PGgxPkhlbGxvPC9oMT4=' | head -n 20 || true

echo "=== DATABASES.CJS ==="
rm -rf /home/<user>/r163/probe_out/databases
node /home/<user>/r163/engine/test/cloud/remote/web_api040/databases.cjs /home/<user>/r163/tools /home/<user>/r163/probe_out/databases
