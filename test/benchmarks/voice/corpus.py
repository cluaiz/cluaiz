"""Offline P0 WAV audit. No inference or network access. Print aggregate counts only."""
import hashlib
import json
import sys
import wave
from collections import Counter
from pathlib import Path

RATE = 16000
MAX_FRAMES = RATE * 60


def inspect(path):
    with wave.open(str(path), "rb") as stream:
        rate, channels, width, size = (stream.getframerate(), stream.getnchannels(),
                                       stream.getsampwidth(), stream.getnframes())
        if (rate, channels, width) != (RATE, 1, 2):
            raise ValueError("format")
        if not 0 < size <= MAX_FRAMES:
            raise ValueError("duration")
        frames = stream.readframes(size)
        if len(frames) != size * width:
            raise ValueError("truncated")
        return hashlib.sha256(frames).hexdigest(), size


def inventory(paths):
    counts = Counter()
    unique = set()
    for path in paths:
        counts["scanned"] += 1
        try:
            digest, _ = inspect(path)
        except ValueError as failure:
            counts[str(failure)] += 1
        except (OSError, EOFError, wave.Error):
            counts["unreadable"] += 1
        else:
            counts["duplicate" if digest in unique else "eligible"] += 1
            unique.add(digest)
    return dict(counts)


def validate(manifest):
    """One JSON object per line. Labels and audio stay beside the private manifest."""
    seen, ids, groups = set(), set(), Counter()
    root = manifest.parent.resolve()
    with manifest.open(encoding="utf-8") as src:
        for line in src:
            row = json.loads(line)
            if not isinstance(row, dict) or row.get("source") not in ("synthetic", "consented"):
                raise ValueError("source")
            for key in ("id", "locale", "case", "file", "reference"):
                if not isinstance(row.get(key), str) or not row[key].strip():
                    raise ValueError(key)
            path = (root / row["file"]).resolve()
            if not path.is_relative_to(root) or not path.is_file():
                raise ValueError("path")
            digest, size = inspect(path)
            if digest in seen or row["id"] in ids:
                raise ValueError("duplicate")
            end = row.get("speech_end_frame")
            if type(end) is not int or not 0 < end <= size:
                raise ValueError("speech_end_frame")
            seen.add(digest)
            ids.add(row["id"])
            groups[row["locale"]] += 1
    if len(seen) < 30:
        raise ValueError("need at least 30 unique recordings")
    return {"recordings": len(seen), "locale_groups": len(groups)}


if __name__ == "__main__":
    if sys.argv[1:] == ["--inventory"]:
        print(json.dumps(inventory(Path(p.rstrip("\r\n")) for p in sys.stdin)))
    elif len(sys.argv) == 2:
        try:
            print(json.dumps(validate(Path(sys.argv[1]))))
        except (ValueError, OSError, EOFError, wave.Error):
            sys.exit("Invalid or incomplete private voice corpus")
    else:
        sys.exit("Usage: corpus.py --inventory < paths.txt | corpus.py manifest.jsonl")
