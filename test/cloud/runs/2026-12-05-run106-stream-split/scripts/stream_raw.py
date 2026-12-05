"""Run 106: the raw streamed chunks of one golden case (CLUAIZ_MTP=on, Qwen3.5-2B-MTP), to see exactly
what the generation loop sent. Usage: python stream_raw.py <out file>"""
import json
import sys
import urllib.request
import golden_server as g

s = g.Server({"CLUAIZ_MTP": "on"})
try:
    body = {"model": g.Q35MTP, "messages": [{"role": "user", "content": "List the planets of the solar system."}], "temperature": 0, "seed": 42, "max_tokens": 200, "think_mode": "off", "stream": True}
    req = urllib.request.Request(f"http://127.0.0.1:{g.PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json", "Authorization": "Bearer " + g.token()})
    chunks = [line.decode() for line in urllib.request.urlopen(req, timeout=600)]
    open(sys.argv[1], "w", encoding="utf-8").write("".join(chunks))
finally:
    s.stop()
