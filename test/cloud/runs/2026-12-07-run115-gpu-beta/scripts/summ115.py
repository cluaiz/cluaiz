"""Run 115: ladder tables from results/ladder_<model>_s<slots>_c<ctx>.out (multi_load.py "level" lines and the
VRAM peak line). One markdown table per model and context size: rows are users, columns slots.
Usage: python3 summ115.py <results dir>"""
import glob
import json
import os
import re
import sys

rows = {}
for p in glob.glob(os.path.join(sys.argv[1], "ladder_*_s*_c*.out")):
    m = re.search(r"ladder_(\w+?)_s(\d+)_c(\d+)\.out$", p)
    model, slots, ctx = m.group(1), int(m.group(2)), int(m.group(3))
    levels, vram = {}, None
    for line in open(p):
        if line.startswith("{"):
            d = json.loads(line)
            if "level" in d:
                levels[d["level"]] = d
            if "vram_peak_mib" in d:
                vram = d["vram_peak_mib"]
    rows.setdefault((model, ctx), {})[slots] = (levels, vram)
for (model, ctx), by_slots in sorted(rows.items()):
    slots = sorted(by_slots)
    print(f"\n#### {model}, ctx_per_slot {ctx}: total t/s / per-user t/s / TTFT p50-p95 s / errors\n")
    print("| users | " + " | ".join(f"slots {s}" for s in slots) + " |")
    print("|---|" + "---|" * len(slots))
    users = sorted({u for s in slots for u in by_slots[s][0]})
    for u in users:
        cells = []
        for s in slots:
            d = by_slots[s][0].get(u)
            cells.append(f"{d['total_tps']:.0f} / {d['user_tps_p50']:.0f} / {d['ttft_p50_s']:.2f}-{d['ttft_p95_s']:.2f} / {d['errors']}" if d else "-")
        print(f"| {u} | " + " | ".join(cells) + " |")
    print("| VRAM peak MiB | " + " | ".join(str(by_slots[s][1]) for s in slots) + " |")
