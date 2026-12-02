#!/usr/bin/env python3
"""Record a command's output with real timing as an asciicast v2 file (no terminal needed).

Usage: rec_cast.py <out.cast> <cols> <rows> -- <command...>
Every chunk the command writes is stored with the second it arrived, so a player (asciinema, agg) shows the
output at the speed it really came. Run the command unbuffered (python3 -u).
"""
import json
import os
import subprocess
import sys
import time

out, cols, rows = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
cmd = sys.argv[sys.argv.index("--") + 1:]
t0 = time.time()
with open(out, "w", encoding="utf-8") as f:
    f.write(json.dumps({"version": 2, "width": cols, "height": rows, "timestamp": int(t0),
                        "env": {"TERM": "xterm-256color"}}) + "\n")
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    fd = p.stdout.fileno()
    while True:
        chunk = os.read(fd, 4096)
        if not chunk:
            break
        text = chunk.decode("utf-8", "replace").replace("\n", "\r\n")
        f.write(json.dumps([round(time.time() - t0, 4), "o", text]) + "\n")
        f.flush()
        sys.stdout.write(chunk.decode("utf-8", "replace"))
        sys.stdout.flush()
    err = p.stderr.read().decode("utf-8", "replace")
    rc = p.wait()
sys.stderr.write(err)
sys.exit(rc)
