"""Repeat the Kokoro TTS -> Whisper STT round trip once (after the Engine's background cuDNN download).
Usage: python repeat_speech.py <base url> <CLUAIZ_HOME> <out dir> <label>
Prints one JSON line per call with HTTP status, seconds and the transcript."""
import base64
import json
import sys
import time
import urllib.error
import urllib.request

BASE, HOME, OUT, LABEL = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
TOKEN = open(f"{HOME}/session.token").read().strip()


def call(path, body):
    req = urllib.request.Request(BASE + path, json.dumps(body).encode(),
                                 {"content-type": "application/json", "authorization": "Bearer " + TOKEN})
    start = time.time()
    try:
        with urllib.request.urlopen(req, timeout=1800) as r:
            return r.status, json.loads(r.read()), time.time() - start
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"null"), time.time() - start


s, d, t = call("/v1/audio/speech", {"model": "kokoro-82m-v1.0-onnx-UINT8", "input": "Rivers carry water to the sea."})
uri = ((d or {}).get("output") or {}).get("audio_data", "")
ok = s == 200 and "," in uri
print(json.dumps({"label": LABEL, "name": "tts", "http": s, "ok": ok, "secs": round(t, 2)}), flush=True)
if ok:
    path = f"{OUT}/{LABEL}-kokoro.wav"
    open(path, "wb").write(base64.b64decode(uri.split(",", 1)[1]))
    s, d, t = call("/v1/audio/transcriptions", {"model": "whisper-large-v3-turbo-INT8", "file": path})
    text = ((d or {}).get("output") or {}).get("text")
    print(json.dumps({"label": LABEL, "name": "stt", "http": s, "ok": s == 200 and bool(text), "secs": round(t, 2),
                      "transcript": text}), flush=True)
