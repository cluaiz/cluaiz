#!/usr/bin/env bash
# openrpc.sh: docs/api/cep/openrpc.json against rpc.discover of the branch's program, and what differs
until [ -e /mnt/r186/out/live3.done ]; do sleep 5; done
cd /mnt/r186/src; O=/mnt/r186/out/openrpc.txt
python3 docs/api/cep/generate_openrpc.py --exe /mnt/r186/fixed/cluaiz > $O 2>&1; echo "EXIT $?" >> $O
cp docs/api/cep/openrpc.json /mnt/r186/tmp/saved.json; python3 docs/api/cep/generate_openrpc.py --exe /mnt/r186/fixed/cluaiz --write >> $O 2>&1
git diff --stat >> $O; git diff -U2 docs/api/cep/openrpc.json | head -150 >> $O; git checkout -q -- docs/api/cep/openrpc.json; touch /mnt/r186/out/openrpc.done
