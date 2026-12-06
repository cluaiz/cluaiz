"""Run 112: soak. USERS clients send streaming chat requests one after another for MINUTES minutes, each with a
random question length and max_tokens (16-256); every 30 s one line: requests done, errors, tokens/s in that
window, the Engine's resident memory (RSS of PID). Engine on port 8011 (started by the caller).
Usage: python soak.py <model id> <users> <minutes> <engine pid>"""
import json, random, sys, threading, time, urllib.request
PORT = 8011
MODEL, USERS, MINUTES, PID = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), int(sys.argv[4])
end_at = time.time() + MINUTES * 60
lock = threading.Lock()
stats = {"done": 0, "errors": 0, "tokens": 0, "first_error": None}


def rss_mb():
    try:
        for line in open(f"/proc/{PID}/status"):
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) // 1024
    except OSError:
        return -1


def user(u):
    rnd = random.Random(u)
    while time.time() < end_at:
        words = " ".join(f"note{rnd.randint(0, 999)}" for _ in range(rnd.randint(0, 300)))
        body = {"model": MODEL, "stream": True, "temperature": 0.7, "think_mode": "off", "max_tokens": rnd.randint(16, 256),
                "messages": [{"role": "user", "content": f"{words} Write about topic {rnd.randint(0, 99)}."}]}
        req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
        n = 0
        try:
            with urllib.request.urlopen(req, timeout=900) as r:
                for raw in r:
                    line = raw.decode(errors="replace").strip()
                    if line.startswith("data:") and line != "data: [DONE]":
                        d = json.loads(line[5:])
                        if "error" in d:
                            raise RuntimeError(json.dumps(d["error"])[:200])
                        if ((d.get("choices") or [{}])[0].get("delta") or {}).get("content"):
                            n += 1
            with lock:
                stats["done"] += 1
                stats["tokens"] += n
        except Exception as e:  # noqa: BLE001
            with lock:
                stats["errors"] += 1
                stats["first_error"] = stats["first_error"] or str(e)[:200]


threads = [threading.Thread(target=user, args=(u,), daemon=True) for u in range(USERS)]
[t.start() for t in threads]
t0 = time.time()
last = 0
while any(t.is_alive() for t in threads):
    time.sleep(30)
    with lock:
        s = dict(stats)
    print(json.dumps({"minute": round((time.time() - t0) / 60, 1), "done": s["done"], "errors": s["errors"],
                      "tokens_per_s": round((s["tokens"] - last) / 30, 1), "rss_mb": rss_mb(), "first_error": s["first_error"]}), flush=True)
    last = s["tokens"]
print(json.dumps({"final": stats}), flush=True)
