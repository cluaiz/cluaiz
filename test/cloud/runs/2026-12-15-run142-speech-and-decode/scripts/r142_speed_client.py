#!/usr/bin/env python3
"""Run 142 Part B client for both Engine /v1/chat/completions and llama-server."""
import json
import pathlib
import sys
import time
import urllib.request

# Args: <mode: engine|llama> <port> <home_or_dash> <model_id> <prompts_json> <out_jsonl>
MODE = sys.argv[1]
PORT = int(sys.argv[2])
HOME = pathlib.Path(sys.argv[3]) if sys.argv[3] != "-" else None
MODEL = sys.argv[4]
PROMPTS_PATH = pathlib.Path(sys.argv[5])
OUT_JSONL = pathlib.Path(sys.argv[6])
URL_BASE = f"http://127.0.0.1:{PORT}"


def auth_headers():
    headers = {"Content-Type": "application/json"}
    if HOME is not None:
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


def main():
    records = []
    if MODE == "engine":
        t_load0 = time.time()
        load_res = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "models.load", "params": {"model": MODEL}})
        load_s = round(time.time() - t_load0, 3)
        records.append({"event": "load", "load_s": load_s, "result": load_res})

    prompts = json.loads(PROMPTS_PATH.read_text(encoding="utf-8"))
    long_prompt = next(p for p in prompts if p["name"] == "long")

    if MODE == "engine":
        body = {
            "model": MODEL,
            "messages": [{"role": "user", "content": long_prompt["text"]}],
            "max_tokens": long_prompt["max_tokens"],
            "temperature": 0,
            "stream": False,
            "cache_prompt": False,
            "think_mode": "off",
            "tool_search": False,
        }
    else:
        body = {
            "messages": [{"role": "user", "content": long_prompt["text"]}],
            "max_tokens": long_prompt["max_tokens"],
            "temperature": 0,
            "stream": False,
            "cache_prompt": False,
            "chat_template_kwargs": {"enable_thinking": False},
        }

    t0 = time.time()
    resp = post("/v1/chat/completions", body)
    wall = round(time.time() - t0, 3)
    timings = resp.get("timings") or {}
    usage = resp.get("usage") or {}
    content = (resp.get("choices") or [{}])[0].get("message", {}).get("content", "")
    rec = {
        "mode": MODE,
        "prompt": "long",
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
