import json,sys
for l in open(sys.argv[1],encoding="utf-8"):
    t=json.loads(l)
    if len(sys.argv)>2 and not t["id"].startswith(sys.argv[2]): continue
    print("##",t["id"],t["n"])
    for x in t["turns"]:
        if "answer" not in x: print("  ERR",x); continue
        print("  U:",x["said"],"\n  A:",x["answer"][:200],"| asks",x["asks"],"check",x["by_check"],"ms",x["ms"],x["error"] or "")
        for c in x["calls"]: print("    ",c["function"],json.dumps(c["given"],ensure_ascii=False)[:330],"->",str(c["back"].get("reason") or c["back"].get("agent_name") or c["back"])[:80])
        print("     jobs",[(j["title"],j["agent"][-4:],j["agent_name"],j["status"]) for j in x["jobs"]])
