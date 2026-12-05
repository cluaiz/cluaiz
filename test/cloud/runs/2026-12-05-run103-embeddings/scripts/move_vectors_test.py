"""Run 103: the one-off move of memory/vectors/*.json, on an isolated home only (never ~/.cluaiz).
A home with 3 live notes, 1 forgotten note and a fact; a vector file of the bge-small model key with
vectors for two live notes made from their current text, one made from an old text, the forgotten
note and the fact. Expected: 2 kept, 3 skipped; the Engine then counts the two notes as embedded."""
import json
import os
import random
import subprocess
import sys
from engine import Engine, HOMES, check, summary
from e2e_embeddings_lib import home_with_models, BGE

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "move_vectors_to_events.py")


def text_hash(text):
    h = 0xCBF29CE484222325
    for b in text.strip().encode("utf-8"):
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


e = home_with_models("move", {"model": BGE, "mode": "always", "device": "cpu", "idle_after_seconds": 0})
registry = json.load(open(os.path.join(e.home, "config", "model_registry.json"), encoding="utf-8"))
entry = registry["installed_models"][BGE]
size = os.path.getsize(os.path.join(entry["local_dir"], os.path.basename(entry["primary_file"]) if "primary_file" in entry else next(f for f in os.listdir(entry["local_dir"]) if f.endswith(".gguf"))))
key = f"{BGE}@{size}"
notes_dir = os.path.join(e.home, "memory", "notes")
os.makedirs(notes_dir)
now = "2026-12-05T00:00:00Z"
notes = [
    {"id": "n:1", "scope": "global", "text": "Deploys go to port 8011.", "status": "confirmed", "valid_from": now, "by": "user", "updated_at": now},
    {"id": "n:2", "scope": "global", "text": "Tea at four.", "status": "active", "valid_from": now, "by": "user", "updated_at": now},
    {"id": "n:3", "scope": "global", "text": "New text of note three.", "status": "confirmed", "valid_from": now, "by": "user", "updated_at": now},
    {"id": "n:4", "scope": "global", "text": "Forgotten.", "status": "invalidated", "valid_from": now, "by": "user", "updated_at": now},
]
with open(os.path.join(notes_dir, "notes.jsonl"), "w", encoding="utf-8") as f:
    for n in notes:
        f.write(json.dumps(n) + "\n")
vec = lambda: [random.uniform(-1, 1) for _ in range(384)]
entries = {
    "n:1": {"hash": text_hash(notes[0]["text"]), "vector": vec()},
    "n:2": {"hash": text_hash(notes[1]["text"]), "vector": vec()},
    "n:3": {"hash": text_hash("Old text of note three."), "vector": vec()},
    "n:4": {"hash": text_hash("Forgotten."), "vector": vec()},
    "fact:/x/.agents/memory/deploy.md": {"hash": 1, "vector": vec()},
}
vectors_dir = os.path.join(e.home, "memory", "vectors")
os.makedirs(vectors_dir)
stem = "".join(c if c.isalnum() or c in "-." else "_" for c in key)
json.dump({"entries": entries}, open(os.path.join(vectors_dir, stem + ".json"), "w"))

dry = subprocess.run([sys.executable, SCRIPT, "--home", e.home], capture_output=True, text=True)
print(dry.stdout, dry.stderr)
check("dry run: 2 kept, 3 skipped, nothing written", "2 vectors kept, 3 skipped" in dry.stdout and os.path.isdir(vectors_dir) and not os.path.exists(os.path.join(e.home, "memory", "sessions", "memory_notes")))
app = subprocess.run([sys.executable, SCRIPT, "--home", e.home, "--apply"], capture_output=True, text=True)
print(app.stdout, app.stderr)
check("apply: vectors folder backed up and removed", os.path.isdir(os.path.join(e.home, "memory", "vectors.before-events")) and not os.path.exists(vectors_dir))
again = subprocess.run([sys.executable, SCRIPT, "--home", e.home], capture_output=True, text=True)
check("run again: nothing to do", "nothing to do" in again.stdout, again.stdout.strip())

e.start()
try:
    cov = e.call("embeddings.status", {"session_id": "memory_notes"})["session"]
    check("the Engine counts the two moved notes as embedded with the bge key", cov.get("note") == {"model": key, "serving": key, "chunks": 2, "embedded": 2}, cov)
    listed = [s["id"] for s in e.call("sessions.list")["sessions"]]
    check("the memory session is not in sessions.list", "memory_notes" not in listed, listed)
finally:
    e.stop()
summary()
