#!/usr/bin/env python3
"""Create lossless git bundles + dirty/untracked tarballs for Engine and Tools."""
import pathlib
import subprocess
import tarfile

WS = pathlib.Path(r"C:\Users\<user>\my\Cluaiz-workspace")
OUT = pathlib.Path(r"C:\Users\<user>\.gemini\antigravity\brain\48c92a4b-3a51-4d40-8a9b-f9443a0f1f07\scratch\r163\transfer")
OUT.mkdir(parents=True, exist_ok=True)


def pack_repo(name: str, repo: pathlib.Path, exclude_prefixes: tuple):
    bundle = OUT / f"{name}.bundle"
    subprocess.run(["git", "-C", str(repo), "bundle", "create", str(bundle), "HEAD"], check=True)

    raw_status = subprocess.check_output(["git", "-C", str(repo), "status", "--porcelain=v1", "-z"])
    dirty_tar = OUT / f"{name}_dirty.tar.gz"
    deleted = []
    files = []
    entries = raw_status.split(b"\0")
    i = 0
    while i < len(entries):
        rec = entries[i]
        i += 1
        if not rec:
            continue
        code = rec[:2].decode("ascii", errors="replace")
        rel = rec[3:].decode("utf-8", errors="surrogateescape")
        if code[0] in ("R", "C") or code[1] in ("R", "C"):
            # skip old path token
            if i < len(entries):
                i += 1
        if any(rel == pref or rel.startswith(pref + "/") for pref in exclude_prefixes):
            continue
        p = repo / rel
        if "D" in code and not p.exists():
            deleted.append(rel)
        elif p.is_file():
            files.append((rel, p))
        elif p.is_dir():
            for sub in sorted(p.rglob("*")):
                if sub.is_file():
                    srel = sub.relative_to(repo).as_posix()
                    if not any(srel == pref or srel.startswith(pref + "/") for pref in exclude_prefixes):
                        files.append((srel, sub))

    with tarfile.open(dirty_tar, "w:gz") as tf:
        for rel, p in files:
            tf.add(str(p), arcname=rel, recursive=False)
    (OUT / f"{name}_deleted.txt").write_text("\n".join(deleted) + ("\n" if deleted else ""), encoding="utf-8")
    print(f"{name}: bundle={bundle.stat().st_size}B dirty_files={len(files)} dirty_tgz={dirty_tar.stat().st_size}B deleted={len(deleted)}")


pack_repo("engine", WS / "Cluaiz-Technologies" / "cluaiz", (".agents", ".claude", "output", "target", "test/cloud/runs"))
pack_repo("tools", WS / "Cluaiz-Technologies" / "cluaiz-tools", ("target", "node_modules"))
