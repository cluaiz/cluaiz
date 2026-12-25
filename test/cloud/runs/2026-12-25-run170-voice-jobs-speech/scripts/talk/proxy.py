"""proxy.py <port> <to>: passes requests on; an assistant message with calls and no text gets an empty text, which the server asks for"""
import http.client, http.server, json, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(s):
        b = json.loads(s.rfile.read(int(s.headers["Content-Length"])))
        for m in b.get("messages", []):
            if m.get("content") is None: m["content"] = ""
        c = http.client.HTTPConnection("127.0.0.1", int(sys.argv[2]), timeout=1800); c.request("POST", s.path, json.dumps(b).encode(), {"Content-Type": "application/json"})
        r = c.getresponse(); s.send_response(r.status); s.send_header("Content-Type", r.getheader("Content-Type") or "text/plain"); s.send_header("Connection", "close"); s.end_headers()
        while (d := r.read1(65536)): s.wfile.write(d); s.wfile.flush()
    def log_message(s, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
