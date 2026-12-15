#!/usr/bin/env python3
"""Run 142b Step 3: HTTP /v1/audio/speech for Audio8, save audio8.wav and record HTTP code, size, duration."""
import base64
import json
import pathlib
import re
import subprocess
import sys
import urllib.error
import urllib.request
import wave

# Args: <port> <home_dir> <audio8_id> <out_dir>
PORT = int(sys.argv[1])
HOME = pathlib.Path(sys.argv[2])
AUDIO8_ID = sys.argv[3]
OUT = pathlib.Path(sys.argv[4])
BASE = f"http://127.0.0.1:{PORT}"
TEXT = "Hello, this is a short speech test from the Cluaiz engine."


def auth_headers():
    h = {"Content-Type": "application/json"}
    tok_path = HOME / "session.token"
    if tok_path.exists():
        tok = tok_path.read_text(encoding="utf-8").strip()
        if tok:
            h["Authorization"] = f"Bearer {tok}"
    return h


def post(path, body):
    req = urllib.request.Request(BASE + path, json.dumps(body).encode("utf-8"), auth_headers())
    try:
        with urllib.request.urlopen(req, timeout=900) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


def wav_info(wav_path: pathlib.Path):
    soxi_full = subprocess.run(["soxi", str(wav_path)], capture_output=True, text=True).stdout.strip()
    soxi_d = subprocess.run(["soxi", "-D", str(wav_path)], capture_output=True, text=True).stdout.strip()
    with wave.open(str(wav_path), "rb") as w:
        dur_py = w.getnframes() / float(w.getframerate()) if w.getframerate() else 0.0
    return {
        "bytes": wav_path.stat().st_size,
        "duration_s_wave": round(dur_py, 4),
        "duration_s_soxi": soxi_d,
        "soxi_full": soxi_full,
    }


def list_voices(model_id):
    code, _, raw = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": "audio.voices", "params": {"model": model_id}})
    try:
        return code, json.loads(raw.decode("utf-8", errors="replace"))
    except Exception:
        return code, raw.decode("utf-8", errors="replace")


def main():
    entry = {"model": AUDIO8_ID, "attempts": []}
    voices = ["default"]
    wav_path = OUT / "audio8.wav"

    for voice in voices:
        code, headers, raw = post("/v1/audio/speech", {"model": AUDIO8_ID, "input": TEXT, "voice": voice})
        ct = headers.get("Content-Type", headers.get("content-type", ""))
        att = {"voice": voice, "http_code": code, "content_type": ct, "raw_bytes": len(raw)}
        if code == 200:
            if raw[:4] == b"RIFF":
                wav_path.write_bytes(raw)
                att["wav"] = wav_info(wav_path)
            else:
                obj = json.loads(raw.decode("utf-8"))
                att["json_status"] = obj.get("status")
                att["returned_model"] = obj.get("model")
                uri = (obj.get("output") or {}).get("audio_data", "")
                if uri.startswith("data:audio/wav;base64,"):
                    wav_path.write_bytes(base64.b64decode(uri.split(",", 1)[1]))
                    att["wav"] = wav_info(wav_path)
                else:
                    att["json_body"] = obj
            entry["attempts"].append(att)
            entry["status"] = "PASS" if ("wav" in att and att["wav"]["bytes"] > 44) else "FAIL"
            (OUT / "audio8_http.json").write_text(json.dumps(entry, indent=2) + "\n", encoding="utf-8")
            print(json.dumps(entry, indent=2))
            sys.exit(0 if entry["status"] == "PASS" else 1)
        else:
            err = raw.decode("utf-8", errors="replace")
            att["error_text"] = err
            entry["attempts"].append(att)
            if voice == "default":
                vc, vbody = list_voices(AUDIO8_ID)
                att["audio_voices"] = {"code": vc, "body": vbody}
                cand = None
                m = re.search(r"(?:voices|available|supported|allowed)[^:]*:\s*([A-Za-z0-9_.\-]+)", err, re.I)
                if m and m.group(1) != "default":
                    cand = m.group(1)
                if not cand and isinstance(vbody, dict):
                    for item in ((vbody.get("result") or {}).get("data")) or []:
                        vid = item.get("id")
                        if vid and vid != "default":
                            cand = vid
                            break
                if cand and cand not in voices:
                    voices.append(cand)

    entry["status"] = "FAIL"
    (OUT / "audio8_http.json").write_text(json.dumps(entry, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(entry, indent=2))
    sys.exit(1)


if __name__ == "__main__":
    main()
