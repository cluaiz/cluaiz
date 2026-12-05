"""One-off move (2026-12-05): <CLUAIZ_HOME>/memory/vectors/<model>.json becomes `embedding` events.

The Engine now keeps vectors as `embedding` events in session logs (agents/src/memory/embeddings.rs)
and no longer reads memory/vectors/. Notes live in the memory session `memory_notes`. This script
writes, for every live note whose kept vector was made from its current text, a `note` event and
its `embedding` event into that session (files store), so those notes are not embedded again.
Vectors of notes that changed or are gone, and of project facts (`fact:<path>`), are skipped: the
Engine embeds them again when they are next matched or when the background queue reaches them.

The vectors folder is copied to vectors.before-events/ and then removed, only with --apply. A home
whose memory_notes session already exists is left alone. When config/storage.json routes sessions
to another store than files, the script stops: move the notes there by letting the Engine embed them.

Dry run (default) prints counts; --apply writes. Run again: nothing to do.

    python move_vectors_to_events.py --home <CLUAIZ_HOME> [--apply]
"""
import argparse
import base64
import datetime
import json
import math
import os
import shutil
import struct
import sys
import uuid

SESSION = "memory_notes"


def text_hash(text):
    h = 0xCBF29CE484222325
    for b in text.strip().encode("utf-8"):
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def f16b64(vector):
    norm = math.sqrt(sum(x * x for x in vector)) or 1.0
    return base64.b64encode(b"".join(struct.pack("<e", x / norm) for x in vector)).decode()


def live_notes(home):
    path = os.path.join(home, "memory", "notes", "notes.jsonl")
    notes = {}
    if os.path.exists(path):
        for line in open(path, encoding="utf-8"):
            try:
                note = json.loads(line)
            except ValueError:
                continue
            notes[note["id"]] = note  # later lines win, as the Engine folds them
    return {i: n for i, n in notes.items() if n.get("status") in ("confirmed", "active")}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--home", required=True)
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    vectors_dir = os.path.join(args.home, "memory", "vectors")
    session_dir = os.path.join(args.home, "memory", "sessions", SESSION)
    if not os.path.isdir(vectors_dir):
        print("no memory/vectors folder: nothing to do")
        return 0
    storage = os.path.join(args.home, "config", "storage.json")
    if os.path.exists(storage):
        primary = json.load(open(storage, encoding="utf-8")).get("default", {}).get("primary", "files")
        if primary != "files":
            print(f"sessions go to store '{primary}', not files: stopped, nothing written")
            return 1
    if os.path.exists(session_dir):
        print(f"{SESSION} exists already: left alone")
        return 0
    notes = live_notes(args.home)
    ts = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"
    events, kept, skipped = [], 0, 0
    written_notes = {}
    for name in sorted(os.listdir(vectors_dir)):
        if not name.endswith(".json"):
            continue
        model = name[:-5]
        # The file name was the model key with characters other than letters, digits, - and . made _
        # ("<id>@<bytes>" -> "<id>_<bytes>"); the key is written back with its @
        head, _, size = model.rpartition("_")
        model_key = f"{head}@{size}" if size.isdigit() else model
        entries = json.load(open(os.path.join(vectors_dir, name), encoding="utf-8")).get("entries", {})
        for key, entry in sorted(entries.items()):
            note = notes.get(key)
            if note is None or entry.get("hash") != text_hash(note["text"]):
                skipped += 1
                continue
            if key not in written_notes:
                note_id = f"ev_{uuid.uuid4().hex}"
                written_notes[key] = note_id
                events.append({"kind": "note", "ref": key, "text": note["text"], "id": note_id})
            vec = entry["vector"]
            events.append({
                "kind": "embedding", "target": written_notes[key], "chunk": 0, "chunks": 1, "source": "note",
                "model": model_key, "dims": len(vec), "hash": f"{text_hash(note['text']):016x}", "enc": "f16b64",
                "vec": f16b64(vec), "author": {"agent": "embedder", "model": model_key},
                "id": f"ev_{uuid.uuid4().hex}",
            })
            kept += 1
    print(f"{len(notes)} live notes; {kept} vectors kept, {skipped} skipped (changed, gone or facts)")
    if not args.apply:
        print("dry run: nothing written; add --apply")
        return 0
    os.makedirs(session_dir)
    with open(os.path.join(session_dir, "events.jsonl"), "w", encoding="utf-8") as f:
        for seq, event in enumerate(events, 1):
            line = {"v": 1, "id": event.pop("id"), "session": SESSION, "seq": seq, "ts": ts, **event}
            f.write(json.dumps(line, ensure_ascii=False, separators=(",", ":")) + "\n")
    header = {"id": SESSION, "title": "note memory", "created": ts, "updated": ts, "last_seq": len(events), "kind": "memory"}
    json.dump(header, open(os.path.join(session_dir, "session.json"), "w", encoding="utf-8"), indent=2)
    backup = os.path.join(args.home, "memory", "vectors.before-events")
    shutil.copytree(vectors_dir, backup)
    shutil.rmtree(vectors_dir)
    print(f"written: {len(events)} events to sessions/{SESSION}; vectors folder copied to {os.path.relpath(backup, args.home)} and removed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
