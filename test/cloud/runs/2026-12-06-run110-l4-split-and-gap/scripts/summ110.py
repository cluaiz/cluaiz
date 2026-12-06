import json, statistics, sys, re, os
root = sys.argv[1]
bins = ["rel", "cff85662", "d4d6542a", "e3210e01"]
cols = ["code", "chat", "list", "long", "pp512 prompt", "pp2048 prompt", "bench pp512", "bench tg128", "bench tg400"]
print("| build | " + " | ".join(cols) + " |"); print("|---" * (len(cols) + 1) + "|")
for b in bins:
    vals = {c: [] for c in cols}
    for r in (1, 2, 3):
        d = f"{root}/regress_{b}"
        for line in open(f"{d}/r{r}_C-auto-serve.md"):
            if not line.startswith("{"): continue
            j = json.loads(line); u = j["usage"]; p = j["prompt"]
            if p in ("pp512", "pp2048"): vals[p + " prompt"].append(u["prompt_tokens"] / (u["time_to_first_token_ms"] / 1000))
            else: vals[p].append(u["tokens_per_second"])
        for line in open(f"{d}/r{r}_C-auto.md"):
            m = re.search(r"\| (pp512|tg128|tg400) \| ([0-9.]+)", line)
            if m: vals["bench " + m.group(1)].append(float(m.group(2)))
    cell = lambda v: f"{statistics.median(v):.2f} ({min(v):.2f}-{max(v):.2f})" if v else "?"
    print(f"| {b} | " + " | ".join(cell(vals[c]) for c in cols) + " |")
