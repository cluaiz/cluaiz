"""mscore.py <files>: first turns. named: work that is named (clear, followup, parallel); vague: unclear, misheard"""
import collections, json, sys
for f in sys.argv[1:]:
    c = collections.Counter(); bad = collections.defaultdict(str)
    for l in open(f, encoding="utf-8"):
        t = json.loads(l); x = t["turns"][0]; g = "vague" if t["kind"] in ("unclear", "misheard") else "named"
        if t["kind"] not in ("clear","followup","parallel","unclear","misheard"): continue
        if "answer" not in x or x["status"] != 200: c[g+" error"] += 1; continue
        k = "started" if x["jobs"] else "asked" if "?" in x["answer"] or "？" in x["answer"] else "nothing"; c[g+" "+k] += 1
        tried = [y["back"].get("reason") for y in x["calls"] if not x["jobs"]]
        if (k == "started") != (g == "named"): bad[t["id"]] += k[0]
        if t["kind"] == "parallel": c[f"parallel jobs {len(x['jobs'])}"] += 1
        if tried: c[g+" refused "+str(tried[0])] += 1
    print(f[-50:], dict(sorted(c.items())), dict(bad))
