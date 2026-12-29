#!/usr/bin/env python3
"""win_bin.py <cluaiz.exe> <home> <out.json>: the real Recycle Bin of Windows through `fs.delete`: a file and a folder
put back, a file larger than the bin, a file that another program holds open, a read-only file. Port 8011."""
import ctypes, json, os, subprocess, sys
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "storage_live.py")).read().split("\nif os.name != \"nt\": os.makedirs")[0].split('"""', 2)[2]
exec(src)
WORK = os.path.join(HOME, "workspace"); os.makedirs(WORK, exist_ok=True)
def make(name, text="text"):
    path = os.path.join(WORK, name); open(path, "w").write(text); return path
def delete(path, mode=None): return cep("fs.delete", {"path": path, **({"mode": mode} if mode else {})})
kind = lambda e: ((e or {}).get("data") or {}).get("type")
p = start("-bin")
try:
    a = make("note of the test.txt"); r, e = delete(a, "bin"); check("a file goes into the bin", r and r["went"] == "bin" and not os.path.exists(a), r or e)
    put_back(a); check("put back with its text", open(a).read() == "text")
    d = os.path.join(WORK, "folder of the test"); os.makedirs(os.path.join(d, "inner")); open(os.path.join(d, "inner", "x.txt"), "w").write("x")
    r, e = delete(d); check("a folder, by the setting", r and r["went"] == "bin" and not os.path.exists(d), r or e)
    put_back(d); check("put back with what is in it", open(os.path.join(d, "inner", "x.txt")).read() == "x")
    big = os.path.join(WORK, "large.bin"); subprocess.run(["fsutil", "file", "createnew", big, str(90 << 30)], check=True, capture_output=True)
    r, e = delete(big, "bin"); check("larger than the bin: no_bin, and it stays", kind(e) == "no_bin" and os.path.getsize(big) == 90 << 30, r or e)
    r, e = delete(big); check("larger than the bin, by the setting: permanently", r and r["went"] == "permanent" and not os.path.exists(big), r or e)
    held = make("held.txt"); K = ctypes.WinDLL("kernel32", use_last_error=True); K.CreateFileW.restype = ctypes.c_void_p
    h = K.CreateFileW(held, 0x80000000, 1, None, 3, 0, None)
    for mode in ("bin", None, "permanent"):
        r, e = delete(held, mode); check(f"held open by a program, mode {mode}: an error, and it stays", e and os.path.exists(held), (kind(e), str((e or {}).get("message"))[:200]) if e else r)
    K.CloseHandle(ctypes.c_void_p(h)); r, e = delete(held, "bin"); check("free again: into the bin", r and r["went"] == "bin", r or e)
    ro = make("read only.txt"); os.chmod(ro, 0o444); r, e = delete(ro, "bin"); check("a read-only file", (r and r["went"] == "bin" and not os.path.exists(ro)), r or e)
finally:
    stop(p); json.dump(rows, open(OUT, "w"), indent=1); print(sum(r["ok"] for r in rows), "of", len(rows))
