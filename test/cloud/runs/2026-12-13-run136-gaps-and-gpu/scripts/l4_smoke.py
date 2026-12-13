import json
import os
import pathlib
import subprocess
import sys
import time
import urllib.request

HOME = pathlib.Path(sys.argv[1]).resolve()
BIN = pathlib.Path(sys.argv[2]).resolve()
OUT = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"

subprocess.run([str(BIN), "pull", "qwen3:0.6b"], env={**os.environ, "CLUAIZ_HOME": str(HOME)},
               stdout=open(OUT / "pull_qwen06b.log", "w"), stderr=subprocess.STDOUT)

env = {**os.environ, "CLUAIZ_HOME": str(HOME), "CLUAIZ_PORT": str(PORT)}
lf = open(OUT / "server_l4_gpu.log", "w")
p = subprocess.Popen([str(BIN), "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
try:
    for _ in range(60):
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=1) as r:
                if r.status == 200 and (HOME / "session.token").exists():
                    break
        except Exception:
            pass
        time.sleep(0.5)

    tok = (HOME / "session.token").read_text().strip()

    def post(path, body):
        r = urllib.request.Request(f"{BASE}{path}", data=json.dumps(body).encode(),
                                   headers={"Content-Type": "application/json", "Authorization": f"Bearer {tok}"})
        with urllib.request.urlopen(r, timeout=120) as resp:
            return json.loads(resp.read())

    models = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "models.list", "params": {}})
    mid = models["result"][0]["id"] if models.get("result") else "qwen3-0.6b-gguf-Q4_K_M"
    s = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "sessions.create", "params": {"title": "l4-smoke"}})
    sid = s["result"]["id"]
    chat = post("/v1/chat/completions", {
        "model": mid,
        "session_id": sid,
        "temperature": 0,
        "max_tokens": 24,
        "think_mode": "off",
        "messages": [{"role": "user", "content": "Reply OK."}],
    })
    gpu_mem = subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used,memory.total", "--format=csv,noheader"], text=True).strip()
    (OUT / "l4_gpu_mem.txt").write_text(gpu_mem + "\n")
    (OUT / "l4_chat.json").write_text(json.dumps({"model_id": mid, "gpu_mem": gpu_mem, "chat": chat}, indent=2))
    print("L4_SMOKE_OK", mid, gpu_mem, chat["engine"]["load"]["placement"])
finally:
    p.terminate()
    p.wait(timeout=10)
    lf.close()
