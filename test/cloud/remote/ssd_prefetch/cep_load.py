#!/usr/bin/env python3
"""Load an installed model in a running cluaiz serve before any chat request (CEP models.load, then tasks.get).

Usage: cep_load.py <port> <model id> [session token file]
llama-server loads its model at start; this does the same for cluaiz serve, so the first recorded request of
both servers starts with the model already loaded. Prints the task's final state; exit 1 when the load fails.
"""
import json
import os
import sys
import time
import urllib.request

port, model = sys.argv[1], sys.argv[2]
token_file = sys.argv[3] if len(sys.argv) > 3 else ""
headers = {"Content-Type": "application/json"}
if token_file and os.path.exists(token_file):
    headers["Authorization"] = "Bearer " + open(token_file).read().strip()


def cep(method, params, i):
    body = {"jsonrpc": "2.0", "id": i, "method": method, "params": params}
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/cep", json.dumps(body).encode(), headers)
    return json.loads(urllib.request.urlopen(req, timeout=600).read())


r = cep("models.load", {"model": model}, 1)
task = (r.get("result") or {}).get("task") or {}
if not task.get("task_id"):
    print(json.dumps(r))
    sys.exit(1)
i = 2
while True:
    time.sleep(1)
    g = cep("tasks.get", {"task_id": task["task_id"]}, i)
    i += 1
    t = (g.get("result") or {}).get("task") or g.get("result") or {}
    status = t.get("status")
    if status not in ("working", "input_required", None):
        print(json.dumps({"status": status, "task": t})[:2000])
        sys.exit(0 if status == "completed" else 1)
    if "error" in g:
        print(json.dumps(g)[:2000])
        sys.exit(1)
