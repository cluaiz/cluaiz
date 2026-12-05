"""Run 106: compares two golden files: every case's text, reasoning, tool calls, finish reason, token
counts and context report must be equal; tokens/s are printed side by side.
Usage: python compare.py <a.json> <b.json>"""
import json
import sys

a, b = (json.load(open(p, encoding="utf-8")) for p in sys.argv[1:3])
same = True
for case in a:
    x, y = a[case], b.get(case, {})
    keys = [k for k in x if k not in ("tokens_per_s", "wall_s")]
    diff = [k for k in keys if x.get(k) != y.get(k)]
    same &= not diff
    print(f"{'SAME' if not diff else 'DIFF'} {case:24} tok/s {x.get('tokens_per_s') or 0:7.1f} vs {y.get('tokens_per_s') or 0:7.1f}" + (f"  differs: {diff}" if diff else ""))
print("ALL SAME" if same else "DIFFERENCES FOUND")
sys.exit(0 if same else 1)
