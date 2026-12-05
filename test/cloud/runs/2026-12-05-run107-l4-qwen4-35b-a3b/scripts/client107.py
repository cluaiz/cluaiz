#!/usr/bin/env python3
"""Run 107 client for one loaded `cluaiz serve`: streamed chat requests, measured the same way for every prompt.

Usage: client107.py <port> <model id> <prompts.json> <think: off|on> [pp sizes, e.g. 512,2048] [tools]
Per request: time to first token (any content or reasoning chunk), completion tokens (usage), generation t/s =
(completion tokens - 1) / (last chunk - first chunk), and the server's own timings when it sends them. Greedy,
no prompt cache reuse. `tools` adds one weather tool request and reports whether a tool call came back.
stdout: one JSON line per request; stderr: one table row.
"""
import json, sys, time, urllib.request

port, model, prompts_path, think = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
pp_sizes = [int(x) for x in (sys.argv[5] if len(sys.argv) > 5 else "").split(",") if x]
with_tools = len(sys.argv) > 6 and sys.argv[6] == "tools"
URL = f"http://127.0.0.1:{port}/v1/chat/completions"


def long_text(n_tokens, seed):
    # same text as fair_client.py (about 22 tokens per sentence for Qwen tokenizers)
    words = ["river", "stone", "market", "lantern", "harbor", "orchard", "bridge", "valley", "signal", "garden"]
    out = [f"Report {seed}. Read the notes below and reply with one short sentence."]
    i = 0
    while len(out) * 22 < n_tokens:
        out.append(f"Note {seed}-{i}: the {words[i % 10]} near the {words[(i * 3 + seed) % 10]} counted {(i * 7919 + seed) % 10000} items.")
        i += 1
    return " ".join(out)


def one(name, messages, max_tokens, tools=None):
    body = {"model": model, "messages": messages, "max_tokens": max_tokens, "temperature": 0, "stream": True,
            "stream_options": {"include_usage": True}, "cache_prompt": False, "think_mode": think, "tool_search": False}
    if tools:
        body["tools"] = tools
    req = urllib.request.Request(URL, json.dumps(body).encode(), {"Content-Type": "application/json"})
    t0 = time.time(); first = last = None; usage = timings = None; text = []; reasoning = []; calls = []; chunks = 0
    with urllib.request.urlopen(req, timeout=7200) as r:
        for raw in r:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("data:"):
                continue
            data = line[5:].strip()
            if data == "[DONE]":
                break
            ev = json.loads(data)
            usage = ev.get("usage") or usage
            timings = ev.get("timings") or timings
            for ch in ev.get("choices") or []:
                d = ch.get("delta") or {}
                got = False
                if d.get("content"):
                    text.append(d["content"]); got = True
                if d.get("reasoning_content"):
                    reasoning.append(d["reasoning_content"]); got = True
                if d.get("tool_calls"):
                    calls.append(d["tool_calls"]); got = True
                if got:
                    chunks += 1
                    now = time.time()
                    first = first or now
                    last = now
    n = (usage or {}).get("completion_tokens") or chunks
    gen = (n - 1) / (last - first) if first and last and last > first else 0.0
    rec = {"prompt": name, "ttft_s": round(first - t0, 3) if first else None, "tokens": n, "gen_tps": round(gen, 2),
           "wall_s": round(time.time() - t0, 2), "usage": usage, "timings": timings, "think": think,
           "reasoning_chars": len("".join(reasoning)), "text": "".join(text)[:4000], "tool_calls": calls[:4]}
    print(json.dumps(rec), flush=True)
    print(f"| {name} | first token {rec['ttft_s']} s | {n} tok | {gen:.2f} t/s | prompt {(usage or {}).get('prompt_tokens')} tok | wall {rec['wall_s']} s |",
          file=sys.stderr, flush=True)


for p in json.load(open(prompts_path)):
    one(p["name"], [{"role": "user", "content": p["text"]}], p["max_tokens"])
for n in pp_sizes:
    one(f"pp{n}", [{"role": "user", "content": long_text(n, n)}], 16)
if with_tools:
    tool = [{"type": "function", "function": {"name": "get_weather", "description": "Current weather for a city",
             "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]
    one("tool", [{"role": "user", "content": "What is the weather in Paris right now? Use the tool."}], 256, tool)
