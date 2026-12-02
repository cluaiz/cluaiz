#!/usr/bin/env python3
"""Screen-recording view of the serve test itself: one loaded server, the four prompts of fair_client.py in
order (code, chat, list, long; their own max_tokens; greedy, thinking off, no prompt cache reuse), each answer
streamed, then a table of every prompt's speed. The same client and the same formula for every server.

Usage: stream_seq.py <port> <title line> <setup line> <prompts.json> [model id]
Per prompt: time to first token, tokens (streamed content chunks), generation t/s = (tokens - 1) / (time from
the first to the last token). stderr: one JSON line per prompt.
"""
import json
import sys
import time
import urllib.request

port, title, setup, prompts_path = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
model = sys.argv[5] if len(sys.argv) > 5 else ""
BOLD, DIM, RESET = "\033[1m", "\033[2m", "\033[0m"
prompts = json.load(open(prompts_path))


def one(text, max_tokens):
    body = {"messages": [{"role": "user", "content": text}], "max_tokens": max_tokens, "temperature": 0,
            "stream": True, "stream_options": {"include_usage": True}, "cache_prompt": False}
    if model:
        body.update({"model": model, "think_mode": "off", "tool_search": False})
    else:
        body["chat_template_kwargs"] = {"enable_thinking": False}
    req = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", json.dumps(body).encode(),
                                 {"Content-Type": "application/json"})
    t0 = time.time()
    first = last = None
    chunks = 0
    with urllib.request.urlopen(req, timeout=7200) as r:
        for raw in r:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("data:"):
                continue
            data = line[5:].strip()
            if data == "[DONE]":
                break
            try:
                ev = json.loads(data)
            except json.JSONDecodeError:
                continue
            for ch in ev.get("choices") or []:
                piece = (ch.get("delta") or {}).get("content")
                if piece:
                    now = time.time()
                    if first is None:
                        first = now
                    last = now
                    chunks += 1
                    sys.stdout.write(piece)
                    sys.stdout.flush()
    ttft = (first - t0) if first else 0.0
    tps = (chunks - 1) / (last - first) if first and last > first else 0.0
    return ttft, chunks, tps


print(f"{BOLD}{title}{RESET}")
print(f"{DIM}{setup}{RESET}")
rows = []
for p in prompts:
    print()
    short = p["text"].split("\n")[0][:90]
    print(f"{BOLD}[{p['name']}] > {short}{RESET}")
    ttft, n, tps = one(p["text"], p["max_tokens"])
    print()
    print(f"{DIM}first token {ttft:.1f} s | {n} tokens |{RESET} {BOLD}{tps:.2f} tokens/s{RESET}")
    rows.append((p["name"], ttft, n, tps))
    print(json.dumps({"prompt": p["name"], "ttft_s": round(ttft, 2), "chunks": n, "gen_tps": round(tps, 2)}),
          file=sys.stderr, flush=True)

print()
print(f"{BOLD}{'prompt':<8}{'first token':>14}{'tokens':>9}{'tokens/s':>11}{RESET}")
for name, ttft, n, tps in rows:
    print(f"{name:<8}{ttft:>12.1f} s{n:>9}{tps:>11.2f}")
