"""A store plugin in RAM for tests (the contract in agents/src/memory/backends/plugin.rs), with a switch that
makes it "down": POST /down answers every call with HTTP 503 until POST /up. Counts calls per method.
    python plugin_store.py <port>"""
import json
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOCK = threading.Lock()
EVENTS, HEADERS, BLOBS, RECORDS, CALLS = {}, {}, {}, {}, {}
STATE = {"down": False}


def handle(method, p):
    s = p.get("session")
    if method == "store.last_seq":
        ev = EVENTS.get(s, [])
        return ev[-1]["seq"] if ev else 0
    if method == "store.known_ids":
        have = {e.get("id") for e in EVENTS.get(s, [])}
        return [i for i in p["ids"] if i in have]
    if method == "store.insert":
        EVENTS.setdefault(s, []).extend(p["events"])
        return True
    if method == "store.page":
        ev = EVENTS.get(s, [])
        before = p.get("before")
        if before is not None:
            ev = [e for e in ev if e["seq"] < before]
        limit = p.get("limit") or len(ev)
        return {"events": ev[-limit:], "more": len(ev) > limit}
    if method == "store.all":
        return EVENTS.get(s, [])
    if method == "store.get_header":
        return HEADERS.get(s)
    if method == "store.put_header":
        HEADERS[p["header"]["id"]] = p["header"]
        return True
    if method == "store.headers":
        return list(HEADERS.values())
    if method == "store.delete":
        EVENTS.pop(s, None); HEADERS.pop(s, None)
        return {"files": 1, "bytes": 0}
    if method == "store.put_blob":
        BLOBS[p["hash"]] = p["base64"]; return True
    if method == "store.get_blob":
        return BLOBS.get(p["hash"])
    if method == "store.put_record":
        RECORDS.setdefault(p["kind"], {})[p["id"]] = p["body"]; return True
    if method == "store.records":
        return list(RECORDS.get(p["kind"], {}).values())
    raise ValueError("unknown method " + method)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)

    def do_GET(self):
        with LOCK:
            self.reply(200, {"calls": CALLS, "events": {k: len(v) for k, v in EVENTS.items()}, "down": STATE["down"]})

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)) or 0)
        if self.path in ("/down", "/up"):
            STATE["down"] = self.path == "/down"
            return self.reply(200, STATE)
        if STATE["down"]:
            return self.reply(503, {"error": "down"})
        req = json.loads(body)
        with LOCK:
            CALLS[req["method"]] = CALLS.get(req["method"], 0) + 1
            try:
                result = handle(req["method"], req.get("params") or {})
                self.reply(200, {"jsonrpc": "2.0", "id": req.get("id"), "result": result})
            except Exception as e:
                self.reply(200, {"jsonrpc": "2.0", "id": req.get("id"), "error": {"code": -32000, "message": str(e)}})


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
