#!/usr/bin/env bash
set -uo pipefail
cd /home/<user>/r163/engine
export PATH="/home/<user>/r163/node22/bin:$HOME/.cargo/bin:/usr/local/bin:/usr/bin:/bin:$PATH"

echo "=== CEP_DOCS WRITE & DIFF ==="
CEP_DOCS_WRITE=1 cargo test --locked -p cluaiz-api --no-default-features --test cep_docs > /home/<user>/r163/probe_out/extra/cep_docs_write.log 2>&1 || true
git diff docs/api/cep/agents-tools/tools/tools.call.md > /home/<user>/r163/probe_out/extra/tools_call_doc.diff || true
git checkout -- docs/api/cep/agents-tools/tools/tools.call.md || true
head -n 40 /home/<user>/r163/probe_out/extra/tools_call_doc.diff

echo "=== R163 SIZES ==="
ls -lh /home/<user>/r163/attempts/ /home/<user>/r163/probe_out/ /home/<user>/r163/probe_out/extra/
du -sh /home/<user>/r163/* 2>/dev/null || true

echo "=== PACK COLLECTIBLE TARBALL ==="
cd /home/<user>/r163
tar -czf /home/<user>/r163/run163_bundle.tar.gz \
  machine.txt git_setup.log pipeline.log prepare.log \
  local-source-hashes-lf.json remote-source-hashes.json \
  attempts results probe_out 2>&1 || true
ls -lh /home/<user>/r163/run163_bundle.tar.gz
