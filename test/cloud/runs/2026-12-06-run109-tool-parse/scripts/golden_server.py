"""Run 106: golden outputs of the generation loop, to prove the native/stream split changes nothing.
Starts the Engine (isolated CLUAIZ_HOME, port 8011, never 8000 or ~/.cluaiz) on the models home of
`MODELS` and runs fixed cases at temperature 0 with a fixed seed: thinking on and off, a client tool call,
JSON schema, request stop strings, an image (Qwen3.5-0.8B), MTP (CLUAIZ_MTP=on, Qwen3.5-2B-MTP), a long
chat past a small context (history drop and shift), and a saved-KV restore after a restart. Writes
<out>.json with each case's text, reasoning, tool calls, token counts and tokens/s.
Usage: python golden.py <out name> [cpu|gpu]"""
import base64
import io
import json
import os
import subprocess
import sys
import time
import urllib.request

PORT = 8011
OUT = None
DEVICE = "cpu"
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", "..", ".."))
BIN = os.environ.get("CLUAIZ_BIN", os.path.join(ROOT, "target", "debug", "cluaiz.exe" if os.name == "nt" else "cluaiz"))
HOME = os.environ.get("RUN_HOME", os.path.join(os.environ.get("TEMP", "/tmp"), "cluaiz-run106", "models"))
assert ".cluaiz" not in HOME.replace("cluaiz-run", "")
Q3 = "qwen3-0.6b-gguf-Q4_K_M"
Q35 = "qwen3.5-0.8b-gguf-Q4_K_M"
Q35MTP = os.environ.get("MTP_MODEL", "qwen3.5-2b-mtp-gguf-Q4_K_M")


def settings(ctx=None):
    opt = {"n_gpu_layers": 0 if DEVICE == "cpu" else -1}
    if ctx:
        opt["custom_context_window"] = ctx
    json.dump({"optimization": opt, "embeddings": {"enabled": False}}, open(os.path.join(HOME, "config", "settings.json"), "w"))


class Server:
    def __init__(self, env=None):
        e = dict(os.environ, CLUAIZ_HOME=HOME, CLUAIZ_PORT=str(PORT), CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1", **(env or {}))
        self.log = open(os.path.join(HOME, "server.log"), "ab")
        self.proc = subprocess.Popen([BIN, "serve"], env=e, stdout=self.log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        for _ in range(240):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2)
                return
            except Exception:
                time.sleep(0.5)
        raise RuntimeError("engine did not start")

    def stop(self):
        self.proc.terminate()
        try:
            self.proc.wait(30)
        except Exception:
            self.proc.kill()


def token():
    p = os.path.join(HOME, "session.token")
    return open(p).read().strip() if os.path.exists(p) else ""


def post(path, body):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", json.dumps(body).encode(),
                                 {"Content-Type": "application/json", "Authorization": "Bearer " + token()})
    try:
        return json.loads(urllib.request.urlopen(req, timeout=900).read())
    except urllib.error.HTTPError as e:
        return {"http_error": e.code, "body": e.read().decode(errors="replace")[:500]}


def chat(model, messages, **extra):
    body = {"model": model, "messages": messages, "temperature": 0, "seed": 42, "max_tokens": extra.pop("max_tokens", 160), **extra}
    t = time.time()
    r = post("/v1/chat/completions", body)
    took = time.time() - t
    if "choices" not in r:
        return {"error": r}
    m = r["choices"][0]["message"]
    eng = r.get("engine") or {}
    rep = eng.get("context") or {}
    usage = r.get("usage") or {}
    return {
        "content": m.get("content"),
        "reasoning": m.get("reasoning_content"),
        "tool_calls": [(c["function"]["name"], c["function"]["arguments"]) for c in (m.get("tool_calls") or [])],
        "finish": r["choices"][0].get("finish_reason"),
        "completion_tokens": usage.get("completion_tokens"),
        "prompt_tokens": usage.get("prompt_tokens"),
        "report": {k: rep.get(k) for k in ("prompt_tokens", "processed_tokens", "cache_n", "stop", "truncated", "dropped_messages", "dropped_tokens", "shifted_tokens", "cause", "kv_reuse", "mtp") if k in rep},
        "tokens_per_s": (eng.get("timings") or {}).get("predicted_per_second"),
        "wall_s": round(took, 2),
    }


def cep(method, params):
    return post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).get("result")


def image_uri():
    from PIL import Image
    img = Image.new("RGB", (64, 64), (220, 20, 20))
    for x in range(32, 64):
        for y in range(64):
            img.putpixel((x, y), (20, 20, 220))
    buf = io.BytesIO()
    img.save(buf, "PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


