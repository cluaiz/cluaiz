#!/usr/bin/env python3
"""Run 107 summary: medians over rounds from the raw files in <out dir> (client JSON lines, server timings, power.csv)."""
import csv, datetime as dt, glob, json, os, re, statistics as st, sys
out = sys.argv[1]
med = lambda xs: round(st.median(xs), 2) if xs else None
rng = lambda xs: f"{min(xs):.2f}-{max(xs):.2f}" if xs else "?"

def client(pattern):
    rows = {}
    for f in sorted(glob.glob(os.path.join(out, pattern))):
        for line in open(f):
            r = json.loads(line); rows.setdefault(r["prompt"], []).append(r)
    return rows

print("## Full GPU UD-IQ2_XXS, cluaiz serve, MTP default (on), thinking off: median of 3 (range)")
for name, rs in client("full_serve_r*.off.jsonl").items():
    g = [r["gen_tps"] for r in rs]; t = [r["ttft_s"] for r in rs]
    u = rs[0]["usage"] or {}
    print(f"| {name} | {u.get('prompt_tokens')} | {rs[0]['tokens']} | {med(t)} s | {med(g)} ({rng(g)}) |")
print("## thinking on")
for name, rs in client("full_serve_r*.on.jsonl").items():
    print(f"| {name} | tokens {[r['tokens'] for r in rs]} | reasoning tokens {[ (r['usage'] or {}).get('completion_tokens_details',{}).get('reasoning_tokens') for r in rs]} | reasoning chars {[r['reasoning_chars'] for r in rs]} | ttft {med([r['ttft_s'] for r in rs])} | t/s {med([r['gen_tps'] for r in rs])} ({rng([r['gen_tps'] for r in rs])}) |")
print("## MTP off (one round)")
for name, rs in client("mtpoff.jsonl").items():
    print(f"| {name} | ttft {rs[0]['ttft_s']} | {rs[0]['gen_tps']} |")
print("## MTP accept lines, full serve r1")
for l in open(os.path.join(out, "full_serve_r1.server.log")):
    if "[MTP]" in l: print(" ", l.strip()[-60:])

def server_timings(path):
    return [(int(m.group(1)), float(m.group(2)), int(m.group(3)), float(m.group(4))) for m in
            re.finditer(r"prompt (\d+) tokens in \d+ ms \(([\d.]+) t/s\) \| generation (\d+) tokens in \d+ ms \(([\d.]+) t/s\)", open(path).read())]
for case in ("regress2", "ssd2"):
    print(f"## {case}: cluaiz serve (server timings), prompt order code chat list long pp512 pp2048")
    runs = [server_timings(f) for f in sorted(glob.glob(os.path.join(out, case, "r*_C-auto-serve.server.log")))]
    names = ["code", "chat", "list", "long", "pp512", "pp2048"]
    for i, n in enumerate(names):
        g = [r[i][3] for r in runs if len(r) > i]; p = [r[i][1] for r in runs if len(r) > i]
        print(f"| {n} | gen {med(g)} ({rng(g)}) | prompt {med(p)} ({rng(p)}) | prompt tokens {runs[0][i][0] if len(runs[0])>i else '?'} |")
    ttft = {}
    for f in sorted(glob.glob(os.path.join(out, case, "r*_C-auto-serve.md"))):
        for line in open(f):
            r = json.loads(line); ttft.setdefault(r["prompt"], []).append((r.get("usage") or {}).get("time_to_first_token_ms"))
    print("first token ms (median):", {k: med([x for x in v if x]) for k, v in ttft.items()})
    for f in sorted(glob.glob(os.path.join(out, case, "r*_C-auto.md"))):
        print(" ", os.path.basename(f), [l.split("|")[-3].strip() + " " + l.split("|")[-2].strip() for l in open(f) if "|" in l and ("pp" in l or "tg" in l) and "model" not in l])
    for f in sorted(glob.glob(os.path.join(out, case, "r*.delta"))):
        print(" ", os.path.basename(f), open(f).read().strip())

print("## power by phase (W: median, max; GPU util median; VRAM max MiB)")
steps = [(dt.datetime.fromisoformat(m.group(1).replace("Z", "+00:00")), m.group(2)) for m in
         re.finditer(r"== (\S+Z) (.*)", open(os.path.join(out, "steps.log")).read())]
pw = []
for row in csv.reader(open(os.path.join(out, "power.csv"))):
    try:
        t = dt.datetime.strptime(row[0].strip(), "%Y/%m/%d %H:%M:%S.%f").replace(tzinfo=dt.timezone.utc)
        pw.append((t, float(row[1].split()[0]), float(row[2].split()[0]), float(row[3].split()[0])))
    except Exception:
        pass
for (t0, name), (t1, _) in zip(steps, steps[1:]):
    seg = [p for p in pw if t0 <= p[0] < t1]
    if seg:
        print(f"| {name} | {med([p[1] for p in seg])} | {max(p[1] for p in seg):.1f} | {med([p[2] for p in seg])} % | {max(p[3] for p in seg):.0f} |")
