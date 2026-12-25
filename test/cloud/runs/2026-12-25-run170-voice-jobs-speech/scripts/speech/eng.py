"""eng.py <port> <model> <sets> <tries>: the same recordings through the Engine's own endpoint. tries: en (language=en, as in a call with
an English voice) | en+hi (languages=[en,hi]) | hi | all"""
import base64, collections, io, json, pathlib, sys, time, urllib.request
import soundfile as sf
sys.path[:0] = [str(pathlib.Path(__file__).parent)]
import sets as T
port, model, wanted, tries = sys.argv[1], sys.argv[2], sys.argv[3].split(","), sys.argv[4].split(",")
R = pathlib.Path(__file__).parent/"res"
def ask(uri, how):
    b = {"model": model, "input_source": {"type": "audio", "data": uri}}
    if "+" in how: b["languages"] = how.split("+")
    elif how != "all": b["language"] = how
    r = urllib.request.Request(f"http://127.0.0.1:{port}/v1/audio/transcriptions", json.dumps(b).encode(), {"Content-Type": "application/json"})
    a = time.perf_counter(); o = json.load(urllib.request.urlopen(r, timeout=300)); return o["output"]["text"], time.perf_counter()-a
def rss():
    x = 0
    for p in pathlib.Path("/proc").glob("[0-9]*"):
        try:
            if "voicefix/rel/cluaiz" in (p/"cmdline").read_text(): x = max(x, int([l for l in (p/"status").read_text().splitlines() if l.startswith("VmHWM")][0].split()[1])//1024)
        except OSError: pass
    return x
for s in wanted:
    items = T.SETS[s](); clips = []
    for x in items:
        b = io.BytesIO(); a = T.load(x); sf.write(b, a, 16000, "PCM_16", format="WAV"); clips.append("data:audio/wav;base64,"+base64.b64encode(b.getvalue()).decode())
    ask(clips[0], tries[0])
    for how in tries:
        rows = []
        for x, c in zip(items, clips):
            t, sec = ask(c, how); rows.append({"id": x.get("id", x["file"]), "ref": x["ref"], "hyp": t, "sec": round(sec, 3)})
        tag = f"engine.{model}.{s}.{how}"; json.dump(rows, open(R/f"{tag}.json", "w"), ensure_ascii=False, indent=0)
        o = sorted(r["sec"] for r in rows); print(tag, json.dumps(T.score(rows)), "median %.2f p90 %.2f" % (o[len(o)//2], o[int(len(o)*.9)]), f"peak rss {rss()} MB", flush=True)
