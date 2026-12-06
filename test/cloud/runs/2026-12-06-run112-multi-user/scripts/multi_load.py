"""Run 112: many users on one loaded model. For each level of concurrent users, ROUNDS rounds; in a round all
users send one streaming chat request at the same moment (max_tokens MAX, temperature 0, a different question
each). Per round: total tokens/s (all tokens / round wall time), per-user tokens/s (median of each request's
tokens after its first / time after its first), time to first token p50 / p95, errors. Per level: the median of
the rounds. Engine on port 8011 with an isolated home (started by the caller).
Usage: python multi_load.py <model id> <levels, e.g. 1,4,10,50,100> [rounds] [max_tokens]
Writes one JSON line per round and one "level" line per level to stdout."""
import json
import statistics
import sys
import threading
import time
import urllib.request

PORT = 8011
MODEL = sys.argv[1]
LEVELS = [int(x) for x in sys.argv[2].split(",")]
ROUNDS = int(sys.argv[3]) if len(sys.argv) > 3 else 3
MAX = int(sys.argv[4]) if len(sys.argv) > 4 else 128
TOPICS = ["rivers", "a CPU cache", "five fruits", "a quiet village morning", "the moon", "trains", "tea", "a library",
          "rain", "mountains", "the ocean", "bicycles", "a market", "winter", "bees", "a bridge"]


def one(i, start_at, results):
    body = {"model": MODEL, "stream": True, "max_tokens": MAX, "temperature": 0, "think_mode": "off",
            "messages": [{"role": "user", "content": f"Write a short paragraph about {TOPICS[i % len(TOPICS)]}. (user {i})"}]}
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(),
                                 {"Content-Type": "application/json"})
    while time.time() < start_at:
        time.sleep(0.001)
    t0 = time.time()
    first = None
    chunks = 0
    try:
        with urllib.request.urlopen(req, timeout=1800) as r:
            for raw in r:
                line = raw.decode(errors="replace").strip()
                if not line.startswith("data:") or line == "data: [DONE]":
                    continue
                d = json.loads(line[5:])
                if "error" in d:
                    raise RuntimeError(json.dumps(d["error"])[:200])
                delta = (d.get("choices") or [{}])[0].get("delta") or {}
                if delta.get("content") or delta.get("reasoning_content"):
                    chunks += 1
                    if first is None:
                        first = time.time()
        end = time.time()
        if not chunks:
            raise RuntimeError("no text")
        results.append({"ttft": first - t0, "tokens": chunks,
                        "user_tps": (chunks - 1) / (end - first) if end > first and chunks > 1 else 0.0, "end": end})
    except Exception as e:  # noqa: BLE001 - every failure counts as an error of the round
        results.append({"error": str(e)[:200]})


def pct(values, p):
    values = sorted(values)
    return values[min(len(values) - 1, int(round(p / 100 * (len(values) - 1))))] if values else 0


def round_of(c, r):
    results = []
    start_at = time.time() + 0.5
    threads = [threading.Thread(target=one, args=(r * 1000 + k, start_at, results)) for k in range(c)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    ok = [x for x in results if "error" not in x]
    errors = [x["error"] for x in results if "error" in x]
    wall = (max(x["end"] for x in ok) - start_at) if ok else 0
    return {
        "users": c, "round": r + 1, "requests": len(results), "errors": len(errors),
        "total_tps": round(sum(x["tokens"] for x in ok) / wall, 1) if wall else 0,
        "user_tps_p50": round(statistics.median([x["user_tps"] for x in ok]), 1) if ok else 0,
        "ttft_p50_s": round(pct([x["ttft"] for x in ok], 50), 3), "ttft_p95_s": round(pct([x["ttft"] for x in ok], 95), 3),
        "tokens": sum(x["tokens"] for x in ok), "wall_s": round(wall, 2), "first_error": errors[0] if errors else None,
    }


one(0, 0, [])  # warm-up: loads the model
for c in LEVELS:
    rounds = []
    for r in range(ROUNDS):
        row = round_of(c, r)
        rounds.append(row)
        print(json.dumps(row), flush=True)
    med = lambda k: statistics.median(x[k] for x in rounds)  # noqa: E731
    print(json.dumps({"level": c, "rounds": ROUNDS, "total_tps": med("total_tps"), "user_tps_p50": med("user_tps_p50"),
                      "ttft_p50_s": med("ttft_p50_s"), "ttft_p95_s": med("ttft_p95_s"),
                      "errors": sum(x["errors"] for x in rounds), "requests": sum(x["requests"] for x in rounds)}), flush=True)
