#!/usr/bin/env python3
"""Verify ONNX CUDAExecutionProvider forward pass after cuDNN 9 provisioning on NVIDIA L4."""
import base64
import json
import pathlib
import subprocess
import time
import urllib.error
import urllib.request

R = pathlib.Path.home() / "r143_gpu"
BIN = R / "bin" / "cluaiz"
HOME = R / "home"
OUT = R / "results"
OUT_JSON = {"speech_cuda": {}}

lf = open(OUT / "onnx_cuda_verify.log", "w", encoding="utf-8")
p = subprocess.Popen(
    [str(BIN), "-vv", "serve"],
    stdout=lf,
    stderr=subprocess.STDOUT,
    env={
        "PATH": f"{BIN.parent}:/usr/local/bin:/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(HOME),
        "CLUAIZ_PORT": "8011",
        "CLUAIZ_NONINTERACTIVE": "1",
        "NO_COLOR": "1",
    },
)
try:
    for _ in range(60):
        try:
            with urllib.request.urlopen("http://127.0.0.1:8011/health", timeout=2) as r:
                if r.status == 200 and (HOME / "session.token").exists():
                    break
        except Exception:
            pass
        time.sleep(0.5)
    tok = (HOME / "session.token").read_text(encoding="utf-8").strip()
    for mid, extra in [
        ("kokoro-82m-v1.0-onnx-UINT8", {"voice": "af_heart"}),
        ("audio8-tts-preview-0.6b-onnx-int4", {}),
    ]:
        body = {"model": mid, "input": "Verification of ONNX CUDA execution provider on NVIDIA L4."}
        body.update(extra)
        req = urllib.request.Request(
            "http://127.0.0.1:8011/v1/audio/speech",
            json.dumps(body).encode("utf-8"),
            {"Content-Type": "application/json", "Authorization": f"Bearer {tok}"},
        )
        t0 = time.time()
        try:
            with urllib.request.urlopen(req, timeout=180) as resp:
                d = json.loads(resp.read().decode("utf-8", errors="replace"))
                b64 = (d.get("output") or {}).get("audio_data") or ""
                dec = base64.b64decode(b64) if b64 else b""
                OUT_JSON["speech_cuda"][mid] = {
                    "status": resp.status,
                    "json_status": d.get("status"),
                    "decoded_wav_bytes": len(dec),
                    "is_riff": dec[:4] == b"RIFF",
                    "seconds": round(time.time() - t0, 2),
                }
        except urllib.error.HTTPError as e:
            OUT_JSON["speech_cuda"][mid] = {
                "http_error": e.code,
                "body": e.read().decode("utf-8", errors="replace")[:300],
                "seconds": round(time.time() - t0, 2),
            }
        except Exception as e:
            OUT_JSON["speech_cuda"][mid] = {"exc": repr(e), "seconds": round(time.time() - t0, 2)}
finally:
    p.terminate()
    try:
        p.wait(timeout=15)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()

(OUT / "onnx_cuda_verify.json").write_text(json.dumps(OUT_JSON, indent=2), encoding="utf-8")
print(json.dumps(OUT_JSON, indent=2))
