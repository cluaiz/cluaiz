"""b.py <model> <sets> <langs>: the Engine's Whisper decoding on real speech. langs: en | hi | en+hi (found among these) | all"""
import json, os, pathlib, sys, time, runpy
import numpy as np, onnxruntime as ort
sys.path[:0] = [str(pathlib.Path(__file__).parent)]
import sets as T
from tokenizers import Tokenizer
name, wanted, langs = sys.argv[1], sys.argv[2].split(","), sys.argv[3].split(",")
THREADS = int(os.environ.get("THREADS", "4")); LIMIT = int(os.environ.get("LIMIT", "0")); TS = os.environ.get("TS") == "1"
d = pathlib.Path(name) if name.startswith("/") else T.S/"m"/name; name = d.name
f = lambda k: str(next(iter(sorted(list((d/"onnx").glob(k+"*.onnx"))+list(d.glob(k+"*.onnx"))))))
so = ort.SessionOptions(); so.intra_op_num_threads = THREADS
def rss():
    x = dict(l.split(":", 1) for l in open("/proc/self/status") if ":" in l); return int(x["VmRSS"].split()[0])//1024
r0 = rss(); t0 = time.perf_counter()
S = {k: ort.InferenceSession(f(n), so, providers=["CPUExecutionProvider"]) for k, n in (("enc", "encoder_model"), ("dec", "decoder_model"), ("past", "decoder_with_past_model"))}
load = time.perf_counter()-t0
tok = Tokenizer.from_file(str(d/"tokenizer.json")); gen = json.load(open(d/"generation_config.json")) if (d/"generation_config.json").exists() else {}
I = tok.token_to_id; sot, eot, nots = I("<|startoftranscript|>"), I("<|endoftext|>"), I("<|notimestamps|>")
mels = json.load(open(d/"preprocessor_config.json"))["feature_size"]
def bank():
    k = np.log(6.4)/27; pts = np.linspace(0, 15+np.log(8)/k, mels+2); hz = np.where(pts >= 15, 1000*np.exp(k*(pts-15)), 200*pts/3); q = np.arange(201)*40.0
    up, down = (q-hz[:-2, None])/(hz[1:-1]-hz[:-2])[:, None], (hz[2:, None]-q)/(hz[2:]-hz[1:-1])[:, None]
    return (np.maximum(0, np.minimum(up, down))*(2/(hz[2:]-hz[:-2]))[:, None]).astype("f4")
B = bank(); win = (0.5*(1-np.cos(2*np.pi*np.arange(400)/400))).astype("f4")
def mel(x):
    s = np.zeros(480000, "f4"); s[:min(len(x), 480000)] = x[:480000]; p = np.pad(s, 200, mode="reflect")
    fr = np.lib.stride_tricks.sliding_window_view(p, 400)[::160][:3000]*win
    m = np.log10(np.maximum(B @ (np.abs(np.fft.rfft(fr))**2).T, 1e-10)).astype("f4")
    return ((np.maximum(m, m.max()-8)+4)/4)[None]
def loop(t):
    for n in range(1, 41):
        k = max(4, -(-16//n))
        if len(t) >= n*k and all(t[-n*(i+1):len(t)-n*i] == t[-n:] for i in range(1, k)): return n*(k-1)
    return 0
first = lambda ids, h: S["dec"].run(None, {"input_ids": np.array([ids]), "encoder_hidden_states": h})
ALL = {t: i for t, i in tok.get_vocab().items() if t.startswith("<|") and 4 <= len(t)-0 <= 7 and sot < i < I("<|translate|>") and i < I("<|transcribe|>")}
def run(x, lang):
    a = time.perf_counter(); h = S["enc"].run(None, {"input_features": mel(x)})[0]; b = time.perf_counter(); found = lang
    if "+" in lang or lang == "all":
        l = first([sot], h)[0][0, -1]; among = ALL if lang == "all" else {f"<|{q}|>": I(f"<|{q}|>") for q in lang.split("+")}
        found = max(among, key=lambda q: l[among[q]])[2:-2]
    ids = [sot, I(f"<|{found}|>"), I("<|transcribe|>")]+([] if TS else [nots]); out, past = [], None
    sup = [i for i in gen.get("suppress_tokens") or [] if i >= 0]; beg = gen.get("begin_suppress_tokens") or []
    names = [o.name for o in S["dec"].get_outputs()]; names2 = [o.name for o in S["past"].get_outputs()]
    for step in range(444):
        if past is None: r = first(ids, h); ns = names; past = {}
        else: r = S["past"].run(None, {"input_ids": np.array([[ids[-1]]]), **past}); ns = names2
        for n, v in zip(ns, r):
            if n == "logits": l = v[0, -1].copy()
            else: past[n.replace("present.", "past_key_values.")] = v
        l[sot] = -np.inf; l[sup] = -np.inf; l[nots] = -np.inf
        if not TS: l[nots:] = -np.inf
        if step == 0: l[beg] = -np.inf
        n = int(l.argmax())
        if n == eot: break
        ids.append(n); out.append(n)
        if (k := loop([t for t in out if t < nots])): out = out[:-k]; break
    return tok.decode([t for t in out if t < nots]).strip(), found, b-a, time.perf_counter()-b, len(out)
R = pathlib.Path(__file__).parent/"res"; R.mkdir(exist_ok=True)
for s in wanted:
    items = T.SETS[s]()[:LIMIT or None]; audio = [T.load(x) for x in items]
    run(audio[0], "en" if s in ("en", "ina") else "hi")
    for lang in langs:
        rows = []
        for x, a in zip(items, audio):
            hyp, found, e, c, n = run(a, lang); rows.append({"id": x.get("id", x["file"]), "ref": x["ref"], "hyp": hyp, "lang": found, "enc_s": round(e, 3), "dec_s": round(c, 3), "sec": round(len(a)/16000, 2), "tokens": n})
        tag = f"{name}.{s}.{lang}.t{THREADS}"; json.dump(rows, open(R/f"{tag}.json", "w"), ensure_ascii=False, indent=0)
        g = {}
        for r in rows: g[r["lang"]] = g.get(r["lang"], 0)+1
        tot = sorted(r["enc_s"]+r["dec_s"] for r in rows)
        print(tag, json.dumps(T.score(rows)), "lang", g, "enc %.2f dec %.2f median %.2f p90 %.2f" % (np.mean([r["enc_s"] for r in rows]), np.mean([r["dec_s"] for r in rows]), tot[len(tot)//2], tot[int(len(tot)*.9)]), f"rss {rss()} MB (start {r0}) load {load:.1f}s", flush=True)
