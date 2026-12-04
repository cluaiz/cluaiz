"""One-off move (2026-12-04): API keys in <CLUAIZ_HOME>/config/permission.json get names.

Before: "api_auth": { "required": true, "tokens": ["sk-cluaiz-…", "sk-cluaiz-…"] }
After:  "api_auth": { "required": true, "tokens": [{ "name": "key1", "token": "sk-cluaiz-…" }, …] }

Each key keeps its value and its order; old keys are named key1, key2, … (a name already used is skipped).
Each key now acts as its own user u_token_<name>. `required` and every other setting stay as they are.
The Engine refuses to start on the old format (it never runs with auth silently reset).

Dry run (default) prints what would change, with keys masked. --apply writes it, after copying the
file to permission.json.before-token-names. Run again: nothing to do.

    python migrate_api_token_names.py --home <CLUAIZ_HOME> [--apply]
"""
import argparse
import json
import os
import shutil
import sys


def mask(token):
    return "sk-****" + token[-4:] if len(token) > 8 else "sk-****"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--home", required=True, help="the Cluaiz home folder (CLUAIZ_HOME)")
    parser.add_argument("--apply", action="store_true", help="write the change (default: dry run)")
    args = parser.parse_args()
    path = os.path.join(args.home, "config", "permission.json")
    if not os.path.exists(path):
        print(f"No {path}: nothing to do")
        return 0
    data = json.load(open(path, encoding="utf-8"))
    auth = data.get("api_auth") or {}
    tokens = auth.get("tokens") or []
    if not any(isinstance(t, str) for t in tokens):
        print(f"{path}: keys already have names ({len(tokens)} keys): nothing to do")
        return 0
    used = {t["name"] for t in tokens if isinstance(t, dict) and "name" in t}
    moved, n = [], 1
    for t in tokens:
        if isinstance(t, dict):
            moved.append(t)
            continue
        while f"key{n}" in used:
            n += 1
        moved.append({"name": f"key{n}", "token": t})
        used.add(f"key{n}")
    print(f"{path}: api_auth.required = {auth.get('required')} (unchanged)")
    for t in moved:
        print(f"  {t['name']}: {mask(t['token'])}  -> user u_token_{t['name']}")
    if not args.apply:
        print("Dry run: nothing written. Add --apply to write it.")
        return 0
    backup = path + ".before-token-names"
    shutil.copy2(path, backup)
    auth["tokens"] = moved
    data["api_auth"] = auth
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)
    os.replace(tmp, path)
    print(f"Written. The old file is {backup}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
