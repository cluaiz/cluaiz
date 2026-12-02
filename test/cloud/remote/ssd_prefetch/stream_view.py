#!/usr/bin/env python3
"""Screen-recording view of one streamed answer: the same client and the same speed formula for every server.

Usage: stream_view.py <port> <title line> <setup line> <prompt> <max_tokens> [model id]
Prints the title, the setup, the prompt, then the answer as it streams, then:
  time to first token, generated tokens, generation t/s (tokens after the first / time after the first token).
Tokens are counted as streamed content chunks (llama-server and cluaiz serve send one token per chunk);
the server's own count (usage) is printed too when the server sends it.
Greedy, thinking off, no prompt cache reuse: the request body of fair_client.py.
"""
import json
import sys
import time
import urllib.request

port, title, setup, prompt, max_tokens = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5])
model = sys.argv[6] if len(sys.argv) > 6 else ""
BOLD, DIM, RESET = "\033[1m", "\033[2m", "\033[0m"

print(f"{BOLD}{title}{RESET}")
print(f"{DIM}{setup}{RESET}")
print()
print(f"{BOLD}> {prompt}{RESET}")
print()

body = {"messages": [{"role": "user", "content": prompt}], "max_tokens": max_tokens, "temperature": 0,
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
usage = None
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
        if ev.get("usage"):
            usage = ev["usage"]
        for ch in ev.get("choices") or []:
            text = (ch.get("delta") or {}).get("content")
            if text:
                now = time.time()
                if first is None:
                    first = now
                last = now
                chunks += 1
                sys.stdout.write(text)
                sys.stdout.flush()

print()
print()
if first is None:
    print("no answer text")
    sys.exit(1)
gen = chunks - 1
tps = gen / (last - first) if last > first else 0.0
line = f"first token {first - t0:.1f} s | {chunks} tokens | {BOLD}{tps:.2f} tokens/s{RESET}"
if usage and usage.get("completion_tokens"):
    line += f" | server count {usage['completion_tokens']}"
print(line)
print(json.dumps({"ttft_s": round(first - t0, 2), "chunks": chunks, "gen_tps": round(tps, 2), "usage": usage}),
      file=sys.stderr)
