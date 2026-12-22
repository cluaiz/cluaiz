#!/usr/bin/env python3
"""While tests run: which programs the Engine starts under bwrap, whether /run/user is masked and whether it is
empty inside. Writes flags only; the arguments themselves can hold connection strings and are never written."""
import json, os, sys, time
out, stop = sys.argv[1], sys.argv[2]
seen = {}
NAMES = ["agent-browser", "dbhub", "mongodb-mcp-server", "bash", "sh"]
while not os.path.exists(stop):
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            args = open(f"/proc/{pid}/cmdline", "rb").read().decode("utf8", "replace").split("\0")
            if not args or os.path.basename(args[0]) != "bwrap":
                continue
            text = " ".join(args)
            key = next((n for n in NAMES[:3] if n in text), "shell" if any(os.path.basename(a) in NAMES[3:] for a in args) else "other")
            row = seen.setdefault(key, {"count": 0, "pids": [], "tmpfs_run_user": False, "xdg_runtime_dir": None, "inside_run_user": None, "unshare_net": False})
            if pid not in row["pids"]:
                row["pids"].append(pid); row["count"] += 1
            pairs = list(zip(args, args[1:]))
            row["tmpfs_run_user"] |= any(a == "--tmpfs" and b.startswith("/run/user") for a, b in pairs)
            row["unshare_net"] |= "--unshare-net" in args
            for i, a in enumerate(args[:-2]):
                if a == "--setenv" and args[i + 1] == "XDG_RUNTIME_DIR":
                    row["xdg_runtime_dir"] = args[i + 2]
            kids = open(f"/proc/{pid}/task/{pid}/children").read().split()
            for kid in kids:
                try:
                    row["inside_run_user"] = os.listdir(f"/proc/{kid}/root/run/user")
                except OSError as e:
                    row.setdefault("inside_error", type(e).__name__)
        except (OSError, ValueError):
            continue
    time.sleep(0.15)
for row in seen.values():
    row.pop("pids")
try:
    host = {"host_run_user": sorted(os.listdir("/run/user")), "host_entries_in_own_folder": len(os.listdir(f"/run/user/{os.getuid()}"))}
except OSError as e:
    host = {"host_run_user": type(e).__name__}
json.dump({"host": host, "seen": seen}, open(out, "w"), indent=2)
