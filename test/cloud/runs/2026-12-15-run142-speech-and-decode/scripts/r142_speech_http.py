#!/usr/bin/env python3
"""Run 142 Part A2 HTTP /v1/audio/speech test + WAV extraction & soxi duration check."""
import base64
import json
import pathlib
import re
import subprocess
import sys
import urllib.error
import urllib.request
import wave

# Args: <port> <home_dir> <kokoro_id> <audio8_id> <out_dir>
PORT = int(sys.argv[1])
HOME = pathlib.Path(sys.argv[2])
KOKORO_ID = sys.argv[3]
AUDIO8_ID = sys.argv[4]
OUT = pathlib.Path(sys.argv[5])
BASE = f"http://127.0.0.1:{PORT}"
TEXT = "Hello, this is a short speech test from the Cluaiz engine."


def auth_headers():
    h = {"Content-Type": "application/json"}
    tok = (HOME / "session.token").read_text(encoding="utf-8").strip()
    if tok:
        h["Authorization"] = f"Bearer {tok}"
    return h


def post(path, body):
    req = urllib.request.Request(BASE + path, json.dumps(body).encode("utf-8"), auth_headers())
    try:
        with urllib.request.urlopen(req, timeout=600) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


def wav_duration_info(wav_path: pathlib.Path):
    soxi_out = subprocess.run(["soxi", str(wav_path)], capture_output=True, text=True)
    soxi_dur = subprocess.run(["soxi", "-D", str(wav_path)], capture_output=True, text=True)
    with wave.open(str(wav_path), "rb") as w:
        frames = w.getnframes()
        rate = w.getframerate()
        dur_py = frames / float(rate) if rate else 0.0
    return {
        "bytes": wav_path.stat().st_size,
        "duration_s_wave": round(dur_py, 4),
        "duration_s_soxi": soxi_dur.stdout.strip(),
        "soxi_full": soxi_out.stdout.strip(),
    }


def list_voices(model_id):
    code, _, raw = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "audio.voices", "params": {"model": model_id}})
    try:
        return code, json.loads(raw.decode("utf-8", errors="replace"))
    except Exception:
        return code, raw.decode("utf-8", errors="replace")


def run_one(name, model_id):
    entry = {"name": name, "model": model_id, "attempts": []}
    voices_tried = ["default"]
    wav_path = OUT / f"{name}.wav"

    for voice in voices_tried:
        payload = {"model": model_id, "input": TEXT, "voice": voice}
        code, headers, raw = post("/v1/audio/speech", payload)
        ct = headers.get("Content-Type", headers.get("content-type", ""))
        att = {"voice": voice, "http_code": code, "content_type": ct, "raw_bytes": len(raw)}
        if code == 200:
            if raw[:4] == b"RIFF":
                wav_path.write_bytes(raw)
                att["wav"] = wav_duration_info(wav_path)
            else:
                obj = json.loads(raw.decode("utf-8"))
                att["json_status"] = obj.get("status")
                uri = (obj.get("output") or {}).get("audio_data", "")
                if uri.startswith("data:audio/wav;base64,"):
                    wav_bytes = base64.b64decode(uri.split(",", 1)[1])
                    wav_path.write_bytes(wav_bytes)
                    att["wav"] = wav_duration_info(wav_path)
                else:
                    att["json_body"] = obj
            entry["attempts"].append(att)
            entry["status"] = "PASS" if ("wav" in att and att["wav"]["duration_s_wave"] > 1.0) else "FAIL"
            return entry
        else:
            err_txt = raw.decode("utf-8", errors="replace")
            att["error_text"] = err_txt
            entry["attempts"].append(att)
            if voice == "default":
                vc, vbody = list_voices(model_id)
                att["audio_voices_lookup"] = {"code": vc, "body": vbody}
                cand = None
                if isinstance(vbody, dict):
                    data = ((vbody.get("result") or {}).get("data")) or []
                    for item in data:
                        vid = item.get("id")
                        if vid and vid != "default":
                            cand = vid
                            break
                if not cand:
                    m = re.search(r"available[^:]*:\s*([A-Za-z0-9_.\-]+)", err_txt, re.I)
                    if m:
                        cand = m.group(1)
                if cand and cand not in voices_tried:
                    voices_tried.append(cand)
    entry["status"] = "FAIL"
    return entry


def main():
    res = {
        "kokoro": run_one("kokoro", KOKORO_ID),
        "audio8": run_one("audio8", AUDIO8_ID),
    }
    (OUT / "speech_http.json").write_text(json.dumps(res, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(res, indent=2))
    ok = res["kokoro"]["status"] == "PASS" and res["audio8"]["status"] == "PASS"
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
