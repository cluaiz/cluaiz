"""table.py <before.jsonl,...> <after.jsonl,...>: the counts of the first two repeats of both, as a table"""
import json, sys, pathlib
src = (pathlib.Path(__file__).parent/"score.py").read_text(encoding="utf-8").split("for f in sys.argv")[0]; exec(src)
def rows(files):
    seen = {}
    for f in files:
        for l in open(f, encoding="utf-8"):
            t = json.loads(l); k = t["id"]; seen.setdefault(k, [])
            if len(seen[k]) < 2: seen[k].append(t)
    return [t for v in seen.values() for t in v]
def count(rs, k, lang, *names):
    c = collections.Counter()
    for t in rs:
        if t["kind"] == k and lang in (t["lang"], "all"): c.update(look(t))
    return " ".join(f"{c[n]}" for n in names), c["n"], c["error"]
A, B = rows(sys.argv[1].split(",")), rows(sys.argv[2].split(","))
print(len(A), len(B))
print("| Conversation | Right before | Right after | English | Hindi | Hinglish |\n|---|---|---|---|---|---|")
for k in KINDS:
    f = lambda r, l: "%s of %d" % count(r, k, l, "right")[:2]
    print(f"| {k} | {f(A,'all')} | {f(B,'all')} |", " | ".join(f"{f(A,l)} -> {f(B,l)}" for l in ("en", "hi", "mix")), "|")
for name, r in (("before", A), ("after", B)):
    c = collections.Counter()
    for t in r:
        x = t["turns"]
        if any("answer" not in y for y in x): c["errors"] += 1; continue
        first = x[0]
        if t["kind"] in ("clear", "followup", "followup_busy", "different", "parallel"):
            c["named"] += 1; c["named started at once"] += bool(first["jobs"]); c["named asked"] += not first["jobs"] and "?" in first["answer"]
        if t["kind"] in ("unclear", "misheard"): c["vague"] += 1; c["vague started"] += bool(first["jobs"])
        if t["kind"] in ("followup", "followup_busy"):
            j = x[-1]["jobs"]; c["same work"] += 1; c["same work, two jobs or more"] += len(j) > 1; c["same work, second agent"] += len({y["agent"] for y in j}) > 1
        if t["kind"] == "different" and len(x[-1]["jobs"]) == 2: c["different, two jobs"] += 1; c["different, two agents"] += len({y["agent"] for y in x[-1]["jobs"]}) == 2
    print(name, dict(c))
