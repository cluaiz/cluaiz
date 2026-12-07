"""Run 115: client tool calls on the GPU with slots > 1. Engine on port 8011 (started by the caller).
For each model: 5 requests (seeds 1..5, temperature 0.7) per case, counted as structured `tool_calls` with the
right name and a JSON `city` argument:
  single  : stream off / on x think off / on
  parallel: "weather in Paris and in London" -> two calls in one answer (stream off / on, think off),
            without and with `parallel_tool_calls: true`
  multi   : the call, then the tool result sent back -> a text answer that uses the result (no new call)
Prints one line per case and writes <out>.json with every sample.
Usage: python3 tools115.py <out.json> <model id> [<model id> ...]"""
import json
import sys
import urllib.request

PORT = 8011
OUT, MODELS = sys.argv[1], sys.argv[2:]
N = 5
WEATHER = [{"type": "function", "function": {"name": "get_weather", "description": "Weather of a city",
            "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]


def post(body):
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(),
                                 {"Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=900) as r:
            if not body.get("stream"):
                d = json.loads(r.read())
                c = d["choices"][0]
                return {"calls": [(t["function"]["name"], t["function"]["arguments"], t.get("id")) for t in c["message"].get("tool_calls") or []],
                        "content": c["message"].get("content") or "", "finish": c.get("finish_reason")}
            calls, content, finish = {}, "", None
            for raw in r:
                line = raw.decode(errors="replace").strip()
                if not line.startswith("data:") or line == "data: [DONE]":
                    continue
                d = json.loads(line[5:])
                if "error" in d:
                    return {"error": json.dumps(d["error"])[:300]}
                ch = (d.get("choices") or [{}])[0]
                delta = ch.get("delta") or {}
                content += delta.get("content") or ""
                for t in delta.get("tool_calls") or []:
                    slot = calls.setdefault(t.get("index", 0), {"name": "", "args": "", "id": None})
                    f = t.get("function") or {}
                    slot["name"] += f.get("name") or ""
                    slot["args"] += f.get("arguments") or ""
                    slot["id"] = slot["id"] or t.get("id")
                finish = ch.get("finish_reason") or finish
            return {"calls": [(c["name"], c["args"], c["id"]) for _, c in sorted(calls.items())], "content": content, "finish": finish}
    except urllib.error.HTTPError as e:
        return {"error": f"HTTP {e.code} {e.read().decode(errors='replace')[:300]}"}
    except Exception as e:  # noqa: BLE001
        return {"error": str(e)[:300]}


def good(call):
    try:
        return call[0] == "get_weather" and isinstance(json.loads(call[1] or "{}").get("city"), str)
    except ValueError:
        return False


results = {}
for model in MODELS:
    def body(msgs, seed, stream, think, max_tokens=1024):
        return {"model": model, "messages": msgs, "tools": WEATHER, "temperature": 0.7, "seed": seed,
                "max_tokens": max_tokens, "think_mode": think, "stream": stream}
    ask = [{"role": "user", "content": "What is the weather in Paris right now? Use the tool."}]
    for stream in (False, True):
        for think in ("off", "on"):
            samples = [post(body(ask, s, stream, think)) for s in range(1, N + 1)]
            ok = sum(1 for x in samples if any(good(c) for c in x.get("calls", [])))
            key = f"{model} single stream={stream} think={think}"
            results[key] = {"ok": ok, "of": N, "samples": samples}
            print(f"{key:80} {ok}/{N}", flush=True)
    two = [{"role": "user", "content": "What is the weather in Paris and in London right now? Call the tool once for each city, both calls in this answer."}]
    for stream, ptc in ((False, None), (True, None), (False, True), (True, True)):
        samples = [post({**body(two, s, stream, "off"), **({"parallel_tool_calls": True} if ptc else {})}) for s in range(1, N + 1)]
        ok = sum(1 for x in samples if len([c for c in x.get("calls", []) if good(c)]) >= 2
                 and {json.loads(c[1]).get("city", "").lower() for c in x["calls"] if good(c)} >= {"paris", "london"})
        key = f"{model} parallel stream={stream} parallel_tool_calls={ptc}"
        results[key] = {"ok": ok, "of": N, "samples": samples}
        print(f"{key:80} {ok}/{N}", flush=True)
    for stream in (False, True):
        samples, ok = [], 0
        for s in range(1, N + 1):
            first = post(body(ask, s, False, "off"))
            calls = [c for c in first.get("calls", []) if good(c)]
            if not calls:
                samples.append({"first": first})
                continue
            c = calls[0]
            msgs = ask + [{"role": "assistant", "content": "", "tool_calls": [{"id": c[2] or "call_1", "type": "function", "function": {"name": c[0], "arguments": c[1]}}]},
                          {"role": "tool", "tool_call_id": c[2] or "call_1", "content": json.dumps({"city": "Paris", "temperature_c": 17, "sky": "light rain"})}]
            second = post(body(msgs, s, stream, "off"))
            used = "17" in second.get("content", "") and not second.get("calls")
            ok += used
            samples.append({"first": first, "second": second, "used_result": used})
        key = f"{model} multi-turn stream={stream}"
        results[key] = {"ok": ok, "of": N, "samples": samples}
        print(f"{key:80} {ok}/{N}", flush=True)
json.dump(results, open(OUT, "w"), indent=1, ensure_ascii=False)
