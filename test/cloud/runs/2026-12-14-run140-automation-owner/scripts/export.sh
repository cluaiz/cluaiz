#!/usr/bin/env bash
set -eu
# Run from the Engine repository root on the Windows archive producer.
# The original archive used Git for Windows with core.autocrlf=true.
git -c core.autocrlf=true archive --format=tar.gz -o source.tgz 3c32884063831a9594bf4e6c3b424cfd1b3a1f0c -- .cargo Cargo.toml Cargo.lock agents api assets automation cep cmd context docs engine ffi security terminal test/plugin_testing test/cep tools/cluaiz-builder README.md LICENSE ':!*.pem'
git diff --binary --output=owner.patch 3c328840 c54f6205 -- automation
sha256sum source.tgz owner.patch
