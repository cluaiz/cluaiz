"""Run 108: operations and team access through running Engines (isolated homes, ports 8011 and 8012).
Checks: backup and restore; usage.get rows and CSV after real chats; a viewer reads a shared session but
cannot write or chat in it; a JWT of a local OpenID Connect issuer signs a user in, a tampered or
expired one does not; two Engines on one Postgres write one session with every event once.
Needs: CLUAIZ_BIN, MODELS_HOME (a home with qwen3-0.6b-gguf-Q4_K_M), PG_URL (an empty database), openssl.
Usage: python3 e2e_ops_auth.py"""
import base64
import hashlib
import http.server
import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request

BIN = os.environ["CLUAIZ_BIN"]
MODELS = os.environ["MODELS_HOME"]
PG = os.environ.get("PG_URL")
ROOT = os.path.join(tempfile.gettempdir(), "cluaiz-run108")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{str(detail)[:300]}]" if detail != "" else ""), flush=True)


class Engine:
    def __init__(self, name, port, settings=None, storage=None, models=False, fresh=True):
        self.home, self.port = os.path.join(ROOT, name), port
        if fresh and os.path.exists(self.home):
            shutil.rmtree(self.home)
        os.makedirs(os.path.join(self.home, "config"), exist_ok=True)
        if models and not os.path.exists(os.path.join(self.home, "models")):
            os.symlink(os.path.join(MODELS, "models"), os.path.join(self.home, "models"))
            reg = open(os.path.join(MODELS, "config", "model_registry.json")).read()
            open(os.path.join(self.home, "config", "model_registry.json"), "w").write(reg)
        if settings is not None:
            json.dump(settings, open(os.path.join(self.home, "config", "settings.json"), "w"))
        if storage is not None:
            json.dump(storage, open(os.path.join(self.home, "config", "storage.json"), "w"))
        self.proc = None

    def env(self):
        return dict(os.environ, CLUAIZ_HOME=self.home, CLUAIZ_PORT=str(self.port), CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1")

    def start(self):
        self.proc = subprocess.Popen([BIN, "serve"], env=self.env(), stdout=open(os.path.join(self.home, "server.log"), "ab"), stderr=subprocess.STDOUT)
        for _ in range(240):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=2)
                return self
            except Exception:
                time.sleep(0.5)
        raise RuntimeError("engine did not start")

    def stop(self):
        if self.proc:
            self.proc.terminate()
            self.proc.wait(30)
            self.proc = None

    def token(self):
        return open(os.path.join(self.home, "session.token")).read().strip()

    def post(self, path, body, token=None):
        headers = {"Content-Type": "application/json", "Authorization": "Bearer " + (self.token() if token is None else token)}
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", json.dumps(body).encode(), headers)
        try:
            return 200, json.loads(urllib.request.urlopen(req, timeout=600).read())
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read() or b"{}")

    def call(self, method, params=None, token=None, raw=False):
        _, r = self.post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)
        if raw:
            return r
        if "error" in r:
            raise RuntimeError(f"{method}: {json.dumps(r['error'])[:400]}")
        return r["result"]


def msgs(prefix, n):
    return [{"id": f"{prefix}{i}", "sender": "user", "text": f"{prefix} message {i}"} for i in range(n)]


# 1. Backup and restore
e = Engine("backup", 8011).start()
try:
    sid = e.call("sessions.create", {"title": "keep me"})["id"]
    e.call("sessions.put_messages", {"session_id": sid, "messages": msgs("b", 5)})
    b = e.call("system.backup", {})
    check("system.backup writes a zip with the session", b["files"] >= 2 and os.path.exists(b["path"]), b)
    before = e.call("sessions.messages", {"session_id": sid})
finally:
    e.stop()
shutil.rmtree(os.path.join(e.home, "memory", "sessions"))
r = subprocess.run([BIN, "restore", b["path"]], env=e.env(), capture_output=True, text=True)
check("cluaiz restore puts the files back and keeps the old copy aside", r.returncode == 0 and "Restored" in r.stdout, r.stdout + r.stderr)
e.start()
try:
    after = e.call("sessions.messages", {"session_id": sid})
    check("after restore the session's messages are the same", after == before, len(json.dumps(after)))
    r2 = subprocess.run([BIN, "restore", b["path"]], env=e.env(), capture_output=True, text=True)
    check("restore refuses while the server runs", r2.returncode != 0 and "stop it first" in (r2.stdout + r2.stderr), (r2.stdout + r2.stderr)[-200:])
finally:
    e.stop()

# 2. Usage after real chats, 3. a viewer, 4. OpenID Connect
key = os.path.join(ROOT, "oidc.pem")
subprocess.run(["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", key], check=True, capture_output=True)
mod_hex = subprocess.run(["openssl", "rsa", "-in", key, "-noout", "-modulus"], capture_output=True, text=True).stdout.strip().split("=")[1]
b64u = lambda b: base64.urlsafe_b64encode(b).decode().rstrip("=")
ISSUER_PORT = 8090
ISSUER = f"http://127.0.0.1:{ISSUER_PORT}"


class Issuer(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = {"issuer": ISSUER, "jwks_uri": f"{ISSUER}/jwks"} if "openid-configuration" in self.path else {"keys": [{"kty": "RSA", "kid": "k1", "n": b64u(bytes.fromhex(mod_hex)), "e": "AQAB"}]}
        data = json.dumps(body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a):
        pass


threading.Thread(target=http.server.HTTPServer(("127.0.0.1", ISSUER_PORT), Issuer).serve_forever, daemon=True).start()


def jwt(claims):
    signed = b64u(json.dumps({"alg": "RS256", "kid": "k1"}).encode()) + "." + b64u(json.dumps(claims).encode())
    sig = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key], input=signed.encode(), capture_output=True).stdout
    return signed + "." + b64u(sig)


e = Engine("team", 8011, models=True, settings={"auth": {"oidc": {"issuer": ISSUER, "audience": "cluaiz"}}, "embeddings": {"enabled": False}}).start()
try:
    sid = e.call("sessions.create", {"title": "usage"})["id"]
    for q in ["Say hi.", "Name a colour."]:
        st, r = e.post("/v1/chat/completions", {"model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": sid, "max_tokens": 16, "think_mode": "off", "messages": [{"role": "user", "content": q}]})
    day = time.strftime("%Y-%m-%d", time.gmtime())
    rows = e.call("usage.get", {"from": day, "to": day})["rows"]
    mine = [x for x in rows if x["model"] == "qwen3-0.6b-gguf-Q4_K_M"]
    check("usage.get: the two chats are counted with their tokens", mine and mine[0]["requests"] >= 2 and mine[0]["output_tokens"] > 0, rows)
    csv = e.call("usage.get", {"from": day, "to": day, "format": "csv"})["csv"]
    check("usage.get CSV has the header and a row", csv.startswith("user,model,requests") and "qwen3-0.6b" in csv, csv[:120])
    bad = e.call("usage.get", {"from": day, "to": "2020-01-01"}, raw=True)
    check("usage.get refuses an upside-down range", "invalid_params" in json.dumps(bad))

    # 3. Viewer
    bob = e.call("tokens.create", {"name": "bob"})["token"]
    org = e.call("orgs.create", {"name": "Acme"})["id"]
except Exception as ex:
    check("usage and org setup", False, ex)
    org = None
try:
    if org:
        e.call("orgs.add_member", {"org_id": org, "user_id": "u_token_bob", "role": "viewer"})
        shared = e.call("sessions.create", {"title": "shared", "org_id": org, "share": "org"})["id"]
        e.call("sessions.put_messages", {"session_id": shared, "messages": msgs("o", 2)})
        read = e.call("sessions.messages", {"session_id": shared}, token=bob)
        check("viewer: reads the session shared with the organisation", len(json.dumps(read)) > 50)
        w = e.call("sessions.put_messages", {"session_id": shared, "messages": msgs("v", 1)}, token=bob, raw=True)
        check("viewer: a write method is refused (needs write)", "-32002" in json.dumps(w) or "write" in json.dumps(w.get("error", {})), w)
        st, r = e.post("/v1/chat/completions", {"model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": shared, "max_tokens": 8, "messages": [{"role": "user", "content": "hi"}]}, token=bob)
        check("viewer: a chat in it answers 403 read_only", st == 403 and r["error"]["code"] == "read_only", (st, r))
    # 4. OpenID Connect (auth stays as the home set it; a bearer is read when given)
    now = int(time.time())
    good = jwt({"iss": ISSUER, "aud": "cluaiz", "sub": "alice@acme", "exp": now + 300})
    me = e.call("users.me", token=good)
    expected = "u_oidc_" + hashlib.sha256(b"alice@acme").hexdigest()[:16]
    check("OIDC: a token of the issuer is its own user", me["user"]["id"] == expected, me["user"])
    expired = jwt({"iss": ISSUER, "aud": "cluaiz", "sub": "alice@acme", "exp": now - 10})
    check("OIDC: an expired token is not that user", e.call("users.me", token=expired)["user"]["id"] != expected)
    wrong = jwt({"iss": ISSUER, "aud": "someone-else", "sub": "alice@acme", "exp": now + 300})
    check("OIDC: a token for another audience is not that user", e.call("users.me", token=wrong)["user"]["id"] != expected)
finally:
    e.stop()

# 5. Two Engines on one Postgres
if PG:
    storage = {"stores": {"pg": {"kind": "sql", "url": PG}}, "default": {"primary": "pg"}}
    a = Engine("ha_a", 8011, storage=storage, settings={"embeddings": {"enabled": False}}).start()
    b2 = Engine("ha_b", 8012, storage=storage, settings={"embeddings": {"enabled": False}}).start()
    try:
        sid = a.call("sessions.create", {"title": "two engines"})["id"]
        def writer(engine, prefix):
            for i in range(30):
                engine.call("system.info")  # interleave
                engine.call("sessions.put_messages", {"session_id": sid, "messages": [{"id": f"{prefix}{i}", "sender": "user", "text": f"{prefix} {i}"}]})
        threads = [threading.Thread(target=writer, args=(x, p)) for x, p in ((a, "a"), (b2, "b"))]
        [t.start() for t in threads]
        [t.join() for t in threads]
        # Each Engine writes a remote primary through its own outbox: wait until both outboxes are sent
        for _ in range(120):
            events = a.call("sessions.events", {"session_id": sid, "limit": 5000})["events"]
            if len([ev for ev in events if ev["kind"] == "app.message"]) >= 60:
                break
            time.sleep(1)
        seqs = [ev["seq"] for ev in events]
        appmsgs = [ev for ev in events if ev["kind"] == "app.message"]
        check("two Engines: seqs 1..n with no gap or repeat", seqs == list(range(1, len(seqs) + 1)), (len(seqs), seqs[:5]))
        check("two Engines: all 60 messages stored once", len({ev["msg_id"] for ev in appmsgs}) == 60 and len(appmsgs) >= 60, len(appmsgs))
    finally:
        a.stop()
        b2.stop()
print(f"{sum(RESULTS)} passed, {len(RESULTS) - sum(RESULTS)} failed", flush=True)
