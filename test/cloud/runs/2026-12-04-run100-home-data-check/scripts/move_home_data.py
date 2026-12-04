"""One-off move of a Cluaiz home's data to the names and fields of runs 97-99 (plan step 11).

Dry run by default: prints what would change and changes nothing. `--apply --backup <folder>` first
copies every file it will change into <folder> (same relative paths), then writes. Stop the server
of that home before --apply.

What it moves:
1. config/settings.json: key `chat_memory` -> `session_kv` (same values).
2. memory/sessions/**/kv/memory.json (saved KV records): field `chat_id` -> `session_id`. Without
   this the Engine neither restores nor lists the KV (it is processed again and not counted).
3. memory/sessions/**/events.jsonl: `author` on events written before authors existed:
   `message` / `app.message` with role user -> {"user": <owner>}; role assistant or tool, and
   `tool_call` / `tool_result` -> {"agent": "main"} (the model of old events is not known).
   Other kinds (summaries, automation run steps, retractions) are left as they are.
Reported only (not changed): session folders without a header.
"""
import argparse
import glob
import json
import os
import shutil
import sys

OWNER = "u_owner"


def author_for(event):
    kind = event.get("kind")
    role = event.get("role") or (event.get("message") or {}).get("role")
    if kind in ("message", "app.message"):
        if role == "user":
            return {"user": OWNER}
        if role in ("assistant", "tool"):
            return {"agent": "main"}
        return None
    if kind in ("tool_call", "tool_result"):
        return {"agent": "main"}
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("home")
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--backup")
    a = ap.parse_args()
    if a.apply and not a.backup:
        sys.exit("--apply needs --backup <folder>")
    home = os.path.abspath(a.home)
    changes = []  # (path, new text, summary)

    settings_path = os.path.join(home, "config", "settings.json")
    if os.path.isfile(settings_path):
        settings = json.load(open(settings_path, encoding="utf-8"))
        if "chat_memory" in settings:
            if "session_kv" in settings:
                print("settings.json has both chat_memory and session_kv: left for a person to decide")
            else:
                moved = {("session_kv" if k == "chat_memory" else k): v for k, v in settings.items()}
                changes.append((settings_path, json.dumps(moved, indent=2) + "\n", f"settings.json: chat_memory -> session_kv {settings['chat_memory']}"))

    records = glob.glob(os.path.join(home, "memory", "sessions", "**", "kv", "memory.json"), recursive=True)
    kv_bytes = 0
    for path in records:
        record = json.load(open(path, encoding="utf-8"))
        if "chat_id" in record and "session_id" not in record:
            kv_bytes += record.get("bytes", 0)
            moved = {("session_id" if k == "chat_id" else k): v for k, v in record.items()}
            changes.append((path, json.dumps(moved, indent=2), "kv record chat_id -> session_id"))

    filled = 0
    for path in glob.glob(os.path.join(home, "memory", "sessions", "**", "events.jsonl"), recursive=True):
        raw = open(path, encoding="utf-8").read()
        out, n = [], 0
        for line in raw.splitlines():
            try:
                event = json.loads(line) if line.strip() else None
            except ValueError:
                event = None
            if event is not None and "author" not in event:
                author = author_for(event)
                if author:
                    event["author"] = author
                    line = json.dumps(event, ensure_ascii=False, separators=(",", ":"))
                    n += 1
            out.append(line)
        if n:
            filled += n
            changes.append((path, "\n".join(out) + ("\n" if raw.endswith("\n") else ""), f"events: author on {n} events"))

    no_header = [d for d in glob.glob(os.path.join(home, "memory", "sessions", "*"))
                 if os.path.isdir(d) and not os.path.isfile(os.path.join(d, "session.json"))]

    summary = {}
    for _, _, s in changes:
        key = s.split(":")[0] if s.startswith("events") else s.split(" {")[0]
        summary[key] = summary.get(key, 0) + 1
    print(json.dumps({"files_to_change": len(changes), "by_kind": summary, "events_given_author": filled,
                      "kv_records_bytes": kv_bytes, "session_folders_without_header": [os.path.basename(d) for d in no_header]}, indent=2))
    for path, _, s in changes:
        if not s.startswith(("kv record", "events")):
            print("-", os.path.relpath(path, home), ":", s)
    if not a.apply:
        print("dry run: nothing changed")
        return
    backup = os.path.abspath(a.backup)
    for path, _, _ in changes:
        target = os.path.join(backup, os.path.relpath(path, home))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        shutil.copy2(path, target)
    for path, text, _ in changes:
        temp = path + ".part"
        open(temp, "w", encoding="utf-8", newline="\n").write(text)
        os.replace(temp, path)
    print(f"applied: {len(changes)} files changed, backup in {backup}")


if __name__ == "__main__":
    main()
