"""Run 115: mixed soak. USERS clients for MINUTES minutes; user u does kind u % 3: 0 streaming chat (random
question length, max_tokens 16-256), 1 a tool call (non-streaming, tools given), 2 an embedding request
(EMBED model, 1-20 sentences). Every 30 s one line: done / errors per kind, chat tokens/s in the window, the
Engine's RSS (MB, /proc/PID) and the GPU's used memory (MiB, nvidia-smi).
KINDS in the environment picks the kinds (default chat,tool,embed).
Usage: python3 soak115.py <chat model> <embed model> <users> <minutes> <engine pid>"""
import json, random, subprocess, sys, threading, time, urllib.error, urllib.request
PORT = 8011
MODEL, EMBED, USERS, MINUTES, PID = sys.argv[1], sys.argv[2], int(sys.argv[3]), float(sys.argv[4]), int(sys.argv[5])
end_at = time.time() + MINUTES * 60
lock = threading.Lock()
KINDS = tuple(__import__("os").environ.get("KINDS", "chat,tool,embed").split(","))  # KINDS=chat,tool: no embeddings
stats = {k: {"done": 0, "errors": 0} for k in KINDS}
stats["tokens"] = 0
stats["tool_calls_ok"] = 0
first_errors = []
WEATHER = [{"type": "function", "function": {"name": "get_weather", "description": "Weather of a city",
            "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]
CITIES = ["Paris", "Tokyo", "Lima", "Cairo", "Oslo", "Delhi", "Quito", "Perth"]


def rss_mb():
    try:
        for line in open(f"/proc/{PID}/status"):
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) // 1024
    except OSError:
        return -1


def vram():
    try:
        return int(subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"]).split()[0])
    except Exception:  # noqa: BLE001
        return -1


def req(path, body):
    return urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", json.dumps(body).encode(), {"Content-Type": "application/json"})


def user(u):
    rnd = random.Random(u)
    kind = KINDS[u % 3]
    while time.time() < end_at:
        n, called = 0, False
        try:
            if kind == "chat":
                words = " ".join(f"note{rnd.randint(0, 999)}" for _ in range(rnd.randint(0, 300)))
                body = {"model": MODEL, "stream": True, "temperature": 0.7, "think_mode": "off", "max_tokens": rnd.randint(16, 256),
                        "messages": [{"role": "user", "content": f"{words} Write about topic {rnd.randint(0, 99)}."}]}
                with urllib.request.urlopen(req("/v1/chat/completions", body), timeout=900) as r:
                    for raw in r:
                        line = raw.decode(errors="replace").strip()
                        if line.startswith("data:") and line != "data: [DONE]":
                            d = json.loads(line[5:])
                            if "error" in d:
                                raise RuntimeError(json.dumps(d["error"])[:200])
                            if ((d.get("choices") or [{}])[0].get("delta") or {}).get("content"):
                                n += 1
            elif kind == "tool":
                body = {"model": MODEL, "temperature": 0.7, "seed": rnd.randint(1, 10**6), "think_mode": "off", "max_tokens": 200, "tools": WEATHER,
                        "messages": [{"role": "user", "content": f"What is the weather in {rnd.choice(CITIES)}? Use the tool."}]}
                with urllib.request.urlopen(req("/v1/chat/completions", body), timeout=900) as r:
                    d = json.loads(r.read())
                called = bool(d["choices"][0]["message"].get("tool_calls"))
            else:
                text = " ".join(f"Sentence {rnd.randint(0, 9999)} about {rnd.choice(CITIES)}." for _ in range(rnd.randint(1, 20)))
                with urllib.request.urlopen(req("/v1/embeddings", {"model": EMBED, "input": text}), timeout=900) as r:
                    d = json.loads(r.read())
                if not d.get("data") or not d["data"][0].get("embedding"):
                    raise RuntimeError("no embedding: " + json.dumps(d)[:150])
            with lock:
                stats[kind]["done"] += 1
                stats["tokens"] += n
                stats["tool_calls_ok"] += called
        except urllib.error.HTTPError as e:
            with lock:
                stats[kind]["errors"] += 1
                if len(first_errors) < 10:
                    first_errors.append(f"{kind} HTTP {e.code} {e.read().decode(errors='replace')[:200]}")
        except Exception as e:  # noqa: BLE001
            with lock:
                stats[kind]["errors"] += 1
                if len(first_errors) < 10:
                    first_errors.append(f"{kind} {str(e)[:200]}")


threads = [threading.Thread(target=user, args=(u,), daemon=True) for u in range(USERS)]
[t.start() for t in threads]
t0 = time.time()
last = 0
while any(t.is_alive() for t in threads):
    time.sleep(30)
    with lock:
        s = json.loads(json.dumps(stats))
    print(json.dumps({"minute": round((time.time() - t0) / 60, 1), **{k: s[k] for k in KINDS}, "tool_calls_ok": s["tool_calls_ok"],
                      "chat_tokens_per_s": round((s["tokens"] - last) / 30, 1), "rss_mb": rss_mb(), "vram_mib": vram(),
                      "errors_seen": first_errors[:3]}), flush=True)
    last = s["tokens"]
print(json.dumps({"final": stats, "first_errors": first_errors}), flush=True)
