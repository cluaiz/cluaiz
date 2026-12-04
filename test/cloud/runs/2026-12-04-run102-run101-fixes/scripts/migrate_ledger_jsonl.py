"""One-off move (2026-12-04): each <CLUAIZ_HOME>/memory/sessions/**/ledger.json becomes ledger.jsonl.

The Engine now keeps a chat's ledger (tool hints and tool steps per turn, see agents/src/lifecycle/ledger.rs)
append-only in ledger.jsonl and no longer reads ledger.json. Without this move an old chat starts with an
empty ledger: its earlier turns render without their tool steps once, so their KV cache is not reused.

Each ledger.json is written as one snapshot line, {"op":"snapshot","ledger":<the same JSON>}, and then renamed
to ledger.json.before-jsonl (kept, not deleted). A folder that already has ledger.jsonl is left alone.

Dry run (default) lists what would move; --apply writes it. Run again: nothing to do.

    python migrate_ledger_jsonl.py --home <CLUAIZ_HOME> [--apply]
"""
import argparse
import json
import os
import sys


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--home", required=True)
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    root = os.path.join(args.home, "memory", "sessions")
    found = moved = skipped = broken = 0
    for folder, _, files in os.walk(root):
        if "ledger.json" not in files:
            continue
        found += 1
        old = os.path.join(folder, "ledger.json")
        new = os.path.join(folder, "ledger.jsonl")
        rel = os.path.relpath(old, args.home)
        if os.path.exists(new):
            skipped += 1
            print(f"skip (ledger.jsonl exists): {rel}")
            continue
        try:
            ledger = json.load(open(old, encoding="utf-8"))
        except Exception as e:
            broken += 1
            print(f"not valid JSON, left as it is: {rel} ({e})")
            continue
        print(f"{'move' if args.apply else 'would move'}: {rel} ({len(ledger.get('turns', []))} turns)")
        if args.apply:
            tmp = new + ".tmp"
            with open(tmp, "w", encoding="utf-8") as f:
                f.write(json.dumps({"op": "snapshot", "ledger": ledger}, ensure_ascii=False, separators=(",", ":")) + "\n")
            os.replace(tmp, new)
            os.replace(old, old + ".before-jsonl")
            moved += 1
    print(f"{found} ledger.json found, {moved} moved, {skipped} skipped, {broken} not valid" + ("" if args.apply else " (dry run: nothing written; add --apply)"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
