"""Real human speech and the scores. FLEURS hi_in/en_us (CC-BY-4.0), SLR104 Hindi-English (CC BY-SA 4.0), Common Voice Indian accent (CC0)."""
import csv, hashlib, io, pathlib, re, unicodedata
import numpy as np
S = pathlib.Path("/mnt/work/speech"); H = pathlib.Path("/mnt/work/voicefix"); N = 60
key = lambda s: hashlib.sha256(s.encode()).hexdigest()
def fleurs(lang):
    rows, seen = [], set()
    for r in csv.reader(open(S/f"data/fleurs/{lang}/test.tsv", encoding="utf-8"), delimiter="\t", quoting=csv.QUOTE_NONE):
        if r[0] in seen or int(r[5]) > 15*16000: continue
        seen.add(r[0]); rows.append({"file": f"data/fleurs/{lang}/test/{r[1]}", "id": r[1], "ref": r[2], "start": 0, "end": None})
    return sorted(rows, key=lambda x: key(x["file"]))[:N]
def mixed():
    d = S/"data/slr104/test/transcripts"; text = {}; rows = []
    for l in open(d/"text", encoding="utf-8"):
        k, _, t = l.strip().partition(" "); text[k] = t
    for l in open(d/"segments", encoding="utf-8"):
        k, wav, a, b = l.split(); t = text.get(k, "")
        if re.search(r"[A-Za-z]{3}", t) and re.search(r"[\u0900-\u097f]{2}", t) and 3 <= float(b)-float(a) <= 15:
            rows.append({"file": f"data/slr104/test/{wav}.wav", "id": k, "ref": t, "start": float(a), "end": float(b)})
    return sorted(rows, key=lambda x: key(x["id"]))[:N]
def indian():
    import pyarrow.parquet as pq
    t = pq.read_table(H/"data/cv_india_0.parquet", columns=["path", "sentence", "up_votes", "down_votes", "client_id", "audio"])
    meta = t.select(["path", "sentence", "up_votes", "down_votes", "client_id"]).to_pylist(); rows, who = [], {}
    for i in sorted(range(len(meta)), key=lambda i: key(meta[i]["path"])):
        m = meta[i]
        if m["down_votes"] or m["up_votes"] < 2 or len(m["sentence"].split()) < 4 or who.get(m["client_id"], 0) >= 3: continue
        who[m["client_id"]] = who.get(m["client_id"], 0)+1
        rows.append({"file": m["path"], "id": m["path"], "ref": m["sentence"], "bytes": t["audio"][i].as_py()["bytes"], "start": 0, "end": None})
        if len(rows) == N: break
    return rows
SETS = {"hi": lambda: fleurs("hi_in"), "en": lambda: fleurs("en_us"), "mix": mixed, "ina": indian}
def load(x):
    import soundfile as sf
    a, sr = sf.read(io.BytesIO(x["bytes"]) if "bytes" in x else S/x["file"], dtype="float32"); assert sr == 16000, sr
    if a.ndim > 1: a = a[:, 0]
    return a[int(x["start"]*sr):int(x["end"]*sr) if x["end"] else None]
def norm(t):
    t = unicodedata.normalize("NFC", t.lower())
    t = "".join(c if unicodedata.category(c)[0] in "LMN" else (" " if unicodedata.category(c) != "Cf" else "") for c in t)
    return " ".join(t.split())
def edits(a, b, eq=lambda x, y: x == y):
    d = list(range(len(b)+1))
    for i, x in enumerate(a, 1):
        p, d[0] = d[0], i
        for j, y in enumerate(b, 1): p, d[j] = d[j], min(d[j]+1, d[j-1]+1, p+(not eq(x, y)))
    return d[-1]
# The sound of a word without its script: Devanagari to Latin, then the consonants that spelling keeps apart are joined
C = dict(zip("कखगघङचछजझञटठडढणतथदधनपफबभमयरलवशषसहळ", "k k g g n c c j j n t t d d n t t d d n p f b b m y r l v s s s h l".split()))
V = dict(zip("अआइईउऊऋएऐओऔऑऍािीुूृेैोौॉॅ", "a a i i u u r e e o o o e a i i u u r e e o o o e".split()))
def sound(w):
    out = ""; w = unicodedata.normalize("NFD", w)
    for c in w:
        if c in C: out += C[c]
        elif c in V: out += V[c]
        elif c in "ंँ": out += "n"
        elif c == "ः": out += "h"
        elif unicodedata.category(c)[0] == "M": continue
        else: out += c
    for a, b in (("tion", "shn"), ("ph", "f"), ("sh", "s"), ("ch", "c"), ("kh", "k"), ("gh", "g"), ("th", "t"), ("dh", "d"), ("bh", "b"), ("jh", "j"), ("ck", "k"), ("x", "ks"), ("q", "k"), ("w", "v"), ("z", "j"), ("m", "n")): out = out.replace(a, b)
    if re.search("[a-z]", w): out = re.sub("c(?![eiy])", "k", out) if "ch" not in w else out
    out = re.sub("[aeiouy]", "", out); return re.sub(r"(.)\1+", r"\1", out)
def alike(x, y):
    a, b = sound(x), sound(y)
    if not a or not b: return a == b and (len(x) < 4 and len(y) < 4)
    return edits(a, b) <= max(len(a), len(b))//3
def script(t):
    n = {"dev": 0, "arab": 0, "latin": 0, "other": 0}
    for c in t:
        if c.isalpha():
            u = unicodedata.name(c, ""); n["dev" if u.startswith("DEVANAGARI") else "arab" if u.startswith("ARABIC") else "latin" if u.startswith("LATIN") else "other"] += 1
    return max(n, key=n.get) if sum(n.values()) else "none"
def score(rows):
    we = wn = ce = cn = se = 0; sc = {}
    for r in rows:
        a, b = norm(r["ref"]), norm(r["hyp"]); we += edits(a.split(), b.split()); wn += len(a.split())
        ce += edits(a.replace(" ", ""), b.replace(" ", "")); cn += len(a.replace(" ", "")); se += edits(a.split(), b.split(), alike)
        s = script(r["hyp"]); sc[s] = sc.get(s, 0)+1
    return {"n": len(rows), "wer": round(100*we/wn, 1), "cer": round(100*ce/cn, 1), "sound_wer": round(100*se/wn, 1), "scripts": sc}
