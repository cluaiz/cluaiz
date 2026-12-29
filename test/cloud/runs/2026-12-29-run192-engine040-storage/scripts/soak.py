# soak.py <cluaiz> <home> <out.json> <minutes>: chats, streams, embeddings and speech at the same time on one Engine
import os, random, sys, threading
minutes = float(sys.argv[4]); src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "live.py")).read().split("\np = start(1)\n")[0]; exec(src)
p = start("-soak"); end = time.time() + minutes * 60; stats, errors, mem = {}, [], []
def rss(): return int([l for l in open(f"/proc/{p.pid}/status") if l.startswith("VmRSS")][0].split()[1]) // 1024
def work(n):
    rnd = random.Random(n); kind = ("chat", "stream", "embed", "speech")[n % 4]
    while time.time() < end:
        try:
            msg = [{"role": "user", "content": f"Two sentences about topic {rnd.randint(1, 500)}."}]
            if kind == "embed": s, raw = http("/v1/embeddings", {"model": "all-minilm-l6-v2-embedding-gguf-Q4_K_M", "input": msg[0]["content"]})
            elif kind == "speech": s, raw = http("/v1/audio/speech", {"model": "kokoro-82m-v1.0-onnx-UINT8", "voice": "af_heart", "input": f"Number {rnd.randint(1, 500)} is ready."})
            else: s, raw = http("/v1/chat/completions", {"model": "qwen3.5-2b-gguf-Q4_K_M", "max_tokens": 60, "think_mode": "off", "stream": kind == "stream", "messages": msg})
            ok = s == 200 and b'"error":{' not in raw
            if not ok: errors.append((kind, s, raw[:200].decode()))
        except Exception as e: ok = False; errors.append((kind, repr(e)))
        a = stats.setdefault(kind, [0, 0]); a[0 if ok else 1] += 1
        if kind == "embed": time.sleep(0.05)
th = [threading.Thread(target=work, args=(n,)) for n in range(8)]; [t.start() for t in th]
while any(t.is_alive() for t in th): time.sleep(10); mem.append((rss() if p.poll() is None else -1, vram()))
alive = p.poll() is None; code = stop(p) if alive else p.returncode
d = {"minutes": minutes, "done_and_failed": stats, "server_alive_at_the_end": alive, "exit": code, "rss_and_vram_mib": mem, "errors": errors[:20]}
json.dump(d, open(OUT, "w"), indent=1); print(json.dumps(d))
