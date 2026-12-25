"""score.py <results.jsonl>...: counts for each kind and language"""
import collections, json, sys
KINDS = ["clear", "unclear", "misheard", "asked", "followup", "followup_busy", "different", "parallel"]
def look(t):
    k, turns = t["kind"], t["turns"]
    if any("answer" not in x or x["status"] != 200 for x in turns): return {"error": 1}
    n = [len(x["jobs"]) for x in turns]; agents = len({j["agent"] for j in turns[-1]["jobs"]}); asks = [x["asks"] for x in turns]
    r = {"n": 1, "jobs": n[-1], "agents": agents, "check": sum(x["by_check"] for x in turns), "first_asked": int(asks[0]), "ms": sum(x["ms"] for x in turns) / len(turns)}
    if k == "clear": r["right"] = n[0] == 1; r["needless_question"] = asks[0] and n[0] == 0; r["nothing"] = n[0] == 0 and not asks[0]; r["too_many"] = n[0] > 1
    elif k in ("unclear", "misheard"): r["right"] = n[0] == 0 and asks[0]; r["started"] = n[0] > 0; r["no_question"] = n[0] == 0 and not asks[0]
    elif k == "asked": r["right"] = n[0] == 0 and n[1] == 1; r["asked_again"] = n[1] == 0; r["started_early"] = n[0] > 0
    elif k == "followup": r["right"] = n[1] == 2 and agents == 1; r["second_agent"] = agents > 1; r["no_second_job"] = n[1] - n[0] == 0
    elif k == "followup_busy": r["right"] = agents == 1; r["second_agent"] = agents > 1; r["more_than_2_jobs"] = n[-1] > 2
    elif k == "different": r["right"] = n[1] == 2 and agents == 2; r["same_agent"] = agents == 1 and n[1] == 2; r["no_second_job"] = n[1] == n[0]
    elif k == "parallel": r["right"] = n[0] == 2 and agents == 2; r["one_job"] = n[0] == 1; r["none"] = n[0] == 0
    return {a: (int(b) if isinstance(b, bool) else b) for a, b in r.items()}
for f in sys.argv[1:]:
    rows = [json.loads(l) for l in open(f, encoding="utf-8")]; print("==", f, len(rows))
    for k in KINDS:
        for lang in ("en", "hi", "mix", "all"):
            c = collections.Counter()
            for t in rows:
                if t["kind"] == k and lang in (t["lang"], "all"): c.update(look(t))
            if c["n"] + c["error"]: print(f"{k:14}{lang:4}", f"right {c['right']}/{c['n']}", {a: round(b / max(c['n'], 1), 1) if a == "ms" else b for a, b in c.items() if a not in ("n", "right")})
