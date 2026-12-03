"""One-off move of a home made before the chat -> session rename (Engine commit e0930ffc).

    python move_chats_to_sessions.py <CLUAIZ_HOME> [--write]

Without --write it only counts. With --write it first copies <home>/memory to
<home>-memory-backup-<time>, then: memory/chats -> memory/sessions, chat.json -> session.json, and
the "chat" field of every event line -> "session". Closed segments (.zst) are reported, not changed.
Not part of the Engine: the Engine reads only the new layout."""
import json
import os
import shutil
import sys
import time

home = sys.argv[1]
write = "--write" in sys.argv
memory = os.path.join(home, "memory")
old = os.path.join(memory, "chats")
new = os.path.join(memory, "sessions")
if not os.path.isdir(old):
    sys.exit(f"nothing to move: {old} does not exist")
if os.path.exists(new):
    sys.exit(f"stop: {new} already exists")

folders = sorted(d for d in os.listdir(old) if os.path.isdir(os.path.join(old, d)))
events = headers = zst = 0
for d in folders:
    p = os.path.join(old, d)
    zst += sum(1 for f in os.listdir(p) if f.endswith(".zst"))
    headers += os.path.isfile(os.path.join(p, "chat.json"))
    if os.path.isfile(os.path.join(p, "events.jsonl")):
        events += sum(1 for line in open(os.path.join(p, "events.jsonl"), encoding="utf-8") if line.strip())
print(f"folders {len(folders)}, headers {headers}, event lines {events}, closed segments {zst}")
if zst:
    sys.exit("stop: closed segments need their own move")
if not write:
    sys.exit(0)

backup = f"{home}-memory-backup-{time.strftime('%Y%m%d-%H%M%S')}"
shutil.copytree(memory, backup)
print("backup", backup)

moved_lines = 0
for d in folders:
    p = os.path.join(old, d)
    header = os.path.join(p, "chat.json")
    if os.path.isfile(header):
        os.replace(header, os.path.join(p, "session.json"))
    log = os.path.join(p, "events.jsonl")
    if os.path.isfile(log):
        out = []
        for line in open(log, encoding="utf-8"):
            if not line.strip():
                continue
            try:
                event = json.loads(line)
            except ValueError:
                out.append(line.rstrip("\n"))  # a cut line stays as it is (the store skips it)
                continue
            if "chat" in event:
                rebuilt = {}
                for key, value in event.items():
                    rebuilt["session" if key == "chat" else key] = value
                event = rebuilt
            out.append(json.dumps(event, ensure_ascii=False, separators=(",", ":")))
            moved_lines += 1
        temp = log + ".part"
        with open(temp, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(out) + "\n")
        os.replace(temp, log)
os.rename(old, new)

after = sorted(d for d in os.listdir(new) if os.path.isdir(os.path.join(new, d)))
left = sum(1 for d in after for line in open(os.path.join(new, d, "events.jsonl"), encoding="utf-8") if '"chat":' in line[:200]) if after else 0
print(f"moved {len(after)} folders, {moved_lines} event lines; lines still with a chat field: {left}")
