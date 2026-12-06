"""Run 112: one user's speed, old build against new. The caller starts the Engine; this sends REQS requests
one after another (max_tokens 256, temperature 0, the same questions every time) and prints the median
generation and prompt tokens/s from the Engine's own timings, and the median time to first token.
Usage: python speed.py <model id> <tag> [requests]"""
import json, statistics, sys, time, urllib.request
MODEL, TAG = sys.argv[1], sys.argv[2]
REQS = int(sys.argv[3]) if len(sys.argv) > 3 else 6
QS = ["Write a paragraph about rivers.", "Explain what a CPU cache is.", "Describe a quiet village morning."]
gen, pp, ttft = [], [], []
for i in range(REQS + 1):
    body = {"model": MODEL, "temperature": 0, "think_mode": "off", "max_tokens": 256, "stream": False,
            "messages": [{"role": "user", "content": QS[i % len(QS)] + f" ({i})"}]}
    req = urllib.request.Request("http://127.0.0.1:8011/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    t0 = time.time()
    d = json.loads(urllib.request.urlopen(req, timeout=900).read())
    t = (d.get("engine") or {}).get("timings") or {}
    if i == 0:
        continue  # warm-up
    gen.append(t.get("predicted_per_second") or 0)
    pp.append(t.get("prompt_per_second") or 0)
    ttft.append((t.get("prompt_ms") or 0) / 1000)
print(json.dumps({"tag": TAG, "requests": REQS, "gen_tps_median": round(statistics.median(gen), 2), "gen_tps_all": [round(x, 2) for x in gen],
                  "prompt_tps_median": round(statistics.median(pp), 1), "prompt_s_median": round(statistics.median(ttft), 3)}), flush=True)
