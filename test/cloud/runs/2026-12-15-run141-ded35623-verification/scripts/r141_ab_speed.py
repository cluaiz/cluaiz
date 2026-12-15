#!/usr/bin/env python3
"""Run 141 Run-107 Section 5 sequential speed A/B client (handles optional session.token)."""
import json
import os
import pathlib
import sys
import time
import urllib.request

# Args: <port> <home_dir> <model_id> <prompts_json> <out_jsonl>
PORT = int(sys.argv[1])
HOME = pathlib.Path(sys.argv[2])
MODEL = sys.argv[3]
PROMPTS_PATH = pathlib.Path(sys.argv[4])
OUT_JSONL = pathlib.Path(sys.argv[5])
URL_BASE = f"http://127.0.0.1:{PORT}"


def auth_headers():
    headers = {"Content-Type": "application/json"}
    tok_file = HOME / "session.token"
    if tok_file.exists():
        tok = tok_file.read_text(encoding="utf-8").strip()
        if tok:
            headers["Authorization"] = f"Bearer {tok}"
    return headers


def post(path: str, body: dict, timeout: int = 3600):
    req = urllib.request.Request(
        URL_BASE + path,
        json.dumps(body).encode("utf-8"),
        auth_headers(),
    )
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", errors="replace"))


def long_text(n_tokens: int, seed: int) -> str:
    words = ["river", "stone", "market", "lantern", "harbor", "orchard", "bridge", "valley", "signal", "garden"]
    out = [f"Report {seed}. Read the notes below and reply with one short sentence."]
    i = 0
    while len(out) * 22 < n_tokens:
        out.append(f"Note {seed}-{i}: the {words[i % 10]} near the {words[(i * 3 + seed) % 10]} counted {(i * 7919 + seed) % 10000} items.")
        i += 1
    return " ".join(out)


def main():
    t_load0 = time.time()
    load_res = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "models.load", "params": {"model_id": MODEL}})
    load_s = round(time.time() - t_load0, 3)

    prompts = json.loads(PROMPTS_PATH.read_text(encoding="utf-8"))
    long_prompt = next(p for p in prompts if p["name"] == "long")
    jobs = [
        ("long", long_prompt["text"], long_prompt["max_tokens"]),
        ("pp512", long_text(512, 512), 16),
    ]

    records = [{"event": "load", "load_s": load_s, "result": load_res}]
    for name, text, max_tok in jobs:
        body = {
            "model": MODEL,
            "messages": [{"role": "user", "content": text}],
            "max_tokens": max_tok,
            "temperature": 0,
            "stream": False,
            "cache_prompt": False,
            "think_mode": "off",
            "tool_search": False,
        }
        t0 = time.time()
        resp = post("/v1/chat/completions", body)
        wall = round(time.time() - t0, 3)
        timings = resp.get("timings") or {}
        usage = resp.get("usage") or {}
        content = (resp.get("choices") or [{}])[0].get("message", {}).get("content", "")
        rec = {
            "prompt": name,
            "wall_s": wall,
            "timings": timings,
            "usage": usage,
            "content_len": len(content),
        }
        records.append(rec)
        print(json.dumps(rec), flush=True)

    OUT_JSONL.write_text("\n".join(json.dumps(x) for x in records) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
