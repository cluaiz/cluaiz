"""Run 105 (plan P0): chat load baseline on a running Engine (port 8011, isolated home). C concurrent
streaming chat requests, ROUNDS rounds each, max_tokens 128; reports p50/p95 time to first token,
p50 decode tokens per second per request, total throughput and errors.
Usage: python baseline_load.py <model id> <concurrency list, e.g. 1,4> [rounds]"""
import json
import statistics
import sys
import threading
import time
import urllib.request

PORT = 8011
MODEL = sys.argv[1]
LEVELS = [int(x) for x in sys.argv[2].split(",")]
ROUNDS = int(sys.argv[3]) if len(sys.argv) > 3 else 5
PROMPTS = ["Write a short paragraph about rivers.", "Explain what a CPU cache is.", "List five fruits and one fact about each.", "Describe a quiet morning in a village."]


def one(i, results):
    body = {"model": MODEL, "stream": True, "max_tokens": 128, "temperature": 0,
            "messages": [{"role": "user", "content": PROMPTS[i % len(PROMPTS)] + f" (request {i})"}]}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    t0 = time.time()
    first = None
    chunks = 0
    try:
        with urllib.request.urlopen(req, timeout=900) as r:
            for raw in r:
                line = raw.decode(errors="replace").strip()
                if not line.startswith("data:") or line == "data: [DONE]":
                    continue
                d = json.loads(line[5:])
                delta = (d.get("choices") or [{}])[0].get("delta") or {}
                if delta.get("content") or delta.get("reasoning_content"):
                    chunks += 1
                    if first is None:
                        first = time.time()
        end = time.time()
        results.append({"ttft": (first or end) - t0, "tokens": chunks, "decode_tps": (chunks - 1) / (end - first) if first and end > first and chunks > 1 else 0, "total": end - t0})
    except Exception as e:
        results.append({"error": str(e)[:200]})


def pct(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(round(p / 100 * (len(values) - 1))))] if values else 0


one(0, [])  # warm-up: loads the model
for c in LEVELS:
    results = []
    t0 = time.time()
    for r in range(ROUNDS):
        threads = [threading.Thread(target=one, args=(r * c + k, results)) for k in range(c)]
        [t.start() for t in threads]
        [t.join() for t in threads]
    wall = time.time() - t0
    ok = [x for x in results if "error" not in x]
    errors = [x["error"] for x in results if "error" in x]
    tokens = sum(x["tokens"] for x in ok)
    print(json.dumps({
        "concurrency": c, "requests": len(results), "errors": len(errors),
        "ttft_p50_s": round(pct([x["ttft"] for x in ok], 50), 3), "ttft_p95_s": round(pct([x["ttft"] for x in ok], 95), 3),
        "decode_tps_p50": round(statistics.median([x["decode_tps"] for x in ok]) if ok else 0, 1),
        "throughput_tokens_per_s": round(tokens / wall, 1), "wall_s": round(wall, 1),
        "first_error": errors[0] if errors else None,
    }), flush=True)
