#!/usr/bin/env bash
set -eu
# Run from the Engine repository root on the Windows archive producer.
# The original archive used Git for Windows with core.autocrlf=true.
git -c core.autocrlf=true archive --format=tar.gz -o source.tgz 670a244d800e6b3aaa3f3a686fedbefda85681b4 -- .cargo Cargo.toml Cargo.lock agents api assets automation cep cmd context docs engine ffi security terminal test/plugin_testing test/cep tools/cluaiz-builder README.md LICENSE ':!*.pem'
git diff --binary --output=owner.patch 670a244d e922ad31 -- automation
sha256sum source.tgz owner.patch
