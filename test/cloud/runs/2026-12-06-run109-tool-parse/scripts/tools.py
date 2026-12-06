"""Run 109: client tool calls through the Engine with templates whose call tags are special tokens.
For each model and tool_choice, N requests at temperature 0.7 (seeds 1..N): how many come back as a
`tool_calls` answer with the right name and a `city` argument. Uses golden_server (port 8011, isolated
home). Usage: python3 tools.py <out.json> [N]"""
import json
import sys
import golden_server as g

N = int(sys.argv[2]) if len(sys.argv) > 2 else 5
WEATHER = [{"type": "function", "function": {"name": "get_weather", "description": "Weather of a city", "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}}]
results = {}
g.settings()
s = g.Server()
try:
    for model in (g.Q3, g.Q35, g.Q35MTP):
        for choice in ("auto", "required"):
            ok, samples = 0, []
            for seed in range(1, N + 1):
                body = {"model": model, "messages": [{"role": "user", "content": "What is the weather in Paris right now? Use the tool."}], "tools": WEATHER, "tool_choice": choice,
                        "temperature": 0.7, "seed": seed, "max_tokens": 200, "think_mode": "off"}
                r = g.post("/v1/chat/completions", body)
                msg = (r.get("choices") or [{}])[0].get("message", {})
                calls = msg.get("tool_calls") or []
                good = any(c["function"]["name"] == "get_weather" and "city" in json.loads(c["function"]["arguments"] or "{}") for c in calls)
                ok += good
                samples.append({"calls": [(c["function"]["name"], c["function"]["arguments"]) for c in calls], "content": (msg.get("content") or "")[:160], "finish": (r.get("choices") or [{}])[0].get("finish_reason")})
            results[f"{model} {choice}"] = {"calls_ok": ok, "of": N, "samples": samples}
            print(f"{model:32} {choice:9} {ok}/{N}", flush=True)
finally:
    s.stop()
json.dump(results, open(sys.argv[1], "w"), indent=1, ensure_ascii=False)
