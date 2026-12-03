#!/usr/bin/env python3
"""Run 89 laptop part: the four-prompt serve test recorded side by side, Windows laptop, real memory (no cap).

Usage: python lap_record.py plan            -> load Cluaiz once (isolated home, port 8011), print its plan, stop
       python lap_record.py takes NGL NCMOE CTX MC_MIB MC_SHARE THREADS
Order of takes: L, C, C, L. llama-server on port 8091 gets Cluaiz's placement and MoE cache.
Never touches port 8000 or ~/.cluaiz (the model file there is only read).
"""
import os
import re
import subprocess
import sys
import time
import urllib.request

T = os.path.dirname(os.path.abspath(__file__))
CZ = os.path.join(T, "cz", "cluaiz.exe")
LS = os.path.join(T, "llama", "llama-server.exe")
HOME = os.path.join(T, "home")
ID = "minicpm-v-4.7-35b-a3b-gguf-Q6_K"
GGUF = os.path.expanduser(r"~\.cluaiz\models\chat\minicpm-v-4.7-35b-a3b-gguf-Q6_K\MiniCPM-V-4_7-35B-A3B-Q6_K.gguf")
PROMPTS = os.path.join(T, "bench_mtp_prompts.json")
OUT = os.path.join(T, "out")
os.makedirs(OUT, exist_ok=True)
assert ".cluaiz" not in HOME


def up(port, proc, limit=1800):
    for _ in range(limit):
        if proc.poll() is not None:
            return False
        try:
            if urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=2).status == 200:
                return True
        except Exception:
            pass
        time.sleep(1)
    return False


def env_c():
    e = dict(os.environ)
    for k in ("CLUAIZ_MOE_CACHE", "CLUAIZ_EXPERT_PREFETCH"):
        e.pop(k, None)
    e.update(CLUAIZ_HOME=HOME, CLUAIZ_PORT="8011", CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1", CLUAIZ_MTP="off")
    return e


def start_c(tag):
    log = open(os.path.join(OUT, f"{tag}.server.log"), "w", encoding="utf-8")
    p = subprocess.Popen([CZ, "-vv", "serve"], env=env_c(), stdout=log, stderr=subprocess.STDOUT)
    t0 = time.time()
    if not up(8011, p):
        raise SystemExit(f"{tag}: cluaiz serve did not start")
    r = subprocess.run([sys.executable, os.path.join(T, "cep_load.py"), "8011", ID, os.path.join(HOME, "session.token")],
                       capture_output=True, text=True)
    open(os.path.join(OUT, f"{tag}.load.json"), "w").write(r.stdout + r.stderr)
    return p, time.time() - t0


def stop(p):
    p.terminate()
    try:
        p.wait(60)
    except subprocess.TimeoutExpired:
        p.kill()


if sys.argv[1] == "plan":
    p, secs = start_c("plan")
    stop(p)
    txt = open(os.path.join(OUT, "plan.server.log"), encoding="utf-8", errors="replace").read()
    for pat in [r"n_gpu_layers = -?\d+ \| n_cpu_moe = \d+[^\n]*", r"MoE cache size =[^\n]*", r"Expert prefetch[^\n]*",
                r"FFI Parameters[^\n]*", r"Loading model[^\n]*", r"mmproj[^\n]*"]:
        for m in re.findall(pat, txt)[:2]:
            print(m)
    print(f"load {secs:.0f} s")
    sys.exit(0)

ngl, ncmoe, ctx, mc, share, threads = sys.argv[2:8]
setup = f"MiniCPM-V 4.7 35B-A3B Q6_K (28.5 GB) | RTX 3050 Laptop 4 GB | 24 GB RAM | NVMe SSD | {threads} threads"
for kind, n in (("L", 1), ("C", 1), ("C", 2), ("L", 2)):
    tag = f"d{n}_{kind}"
    if kind == "L":
        log = open(os.path.join(OUT, f"{tag}.server.log"), "w", encoding="utf-8")
        cmd = [LS, "-m", GGUF, "--host", "127.0.0.1", "--port", "8091", "-t", threads, "-np", "1", "-c", ctx,
               "-ngl", ngl, "-ncmoe", ncmoe, "-fa", "auto", "-ctk", "q8_0", "-ctv", "q8_0"] + ([] if mc == "0" else ["--moe-cache-mib", mc, "--moe-cache-cpu-share", share])
        t0 = time.time()
        p = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
        if not up(8091, p):
            print(f"{tag}: llama-server did not start"); stop(p); continue
        secs = time.time() - t0
        title, port, extra = "llama.cpp (llama-server b12925, same placement as Cluaiz)", "8091", []
    else:
        p, secs = start_c(tag)
        title, port, extra = "Cluaiz Engine 0.2.0 (cluaiz serve, default settings)", "8011", [ID]
    print(f"{tag} load {secs:.0f} s", flush=True)
    with open(os.path.join(OUT, f"{tag}.stats.json"), "w") as st:
        subprocess.run([sys.executable, os.path.join(T, "rec_cast.py"), os.path.join(OUT, f"{tag}.cast"), "96", "40", "--",
                        sys.executable, "-u", os.path.join(T, "stream_seq.py"), port, title, setup, PROMPTS] + extra,
                       stdout=subprocess.DEVNULL, stderr=st)
    print(open(os.path.join(OUT, f"{tag}.stats.json")).read(), flush=True)
    stop(p)
    time.sleep(10)
print("takes done")
