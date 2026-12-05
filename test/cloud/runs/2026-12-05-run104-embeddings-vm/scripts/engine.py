"""Starts and stops a copy of the Engine on an isolated CLUAIZ_HOME and port 8011 (never 8000, never ~/.cluaiz),
and calls CEP methods on it. Used by every script of run 104."""
import json
import os
import shutil
import subprocess
import time
import urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "..", "..", ".."))
BIN = os.environ.get("CLUAIZ_BIN", os.path.join(ROOT, "target", "debug", "cluaiz.exe"))
PORT = 8011
HOMES = os.environ.get("RUN_HOMES", os.path.join(os.environ.get("TEMP", "/tmp"), "cluaiz-run104"))


class Engine:
    def __init__(self, name, storage=None, permission=None, fresh=True):
        self.home = os.path.join(HOMES, name)
        assert ".cluaiz" not in self.home
        if fresh and os.path.exists(self.home):
            shutil.rmtree(self.home)
        os.makedirs(os.path.join(self.home, "config"), exist_ok=True)
        if storage is not None:
            json.dump(storage, open(os.path.join(self.home, "config", "storage.json"), "w"))
        if permission is not None:
            json.dump(permission, open(os.path.join(self.home, "config", "permission.json"), "w"))
        self.proc = None
        self._id = 0

    def start(self):
        env = dict(os.environ, CLUAIZ_HOME=self.home, CLUAIZ_PORT=str(PORT), CLUAIZ_HOST="127.0.0.1", CLUAIZ_NONINTERACTIVE="1")
        self.log = open(os.path.join(self.home, "server.log"), "ab")
        self.proc = subprocess.Popen([BIN, "serve"], env=env, stdout=self.log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        for _ in range(240):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2)
                return self
            except Exception:
                if self.proc.poll() is not None:
                    raise RuntimeError("engine exited; see " + self.home + "/server.log")
                time.sleep(0.5)
        raise RuntimeError("engine did not start")

    def stop(self):
        if self.proc:
            self.proc.terminate()
            try:
                self.proc.wait(20)
            except Exception:
                self.proc.kill()
            self.proc = None

    def session_token(self):
        path = os.path.join(self.home, "session.token")
        return open(path).read().strip() if os.path.exists(path) else ""

    def call(self, method, params=None, token=None, raw=False):
        """token None = the session token (the owner); "" = no token"""
        self._id += 1
        body = {"jsonrpc": "2.0", "id": self._id, "method": method, "params": params or {}}
        headers = {"Content-Type": "application/json"}
        token = self.session_token() if token is None else token
        if token:
            headers["Authorization"] = "Bearer " + token
        req = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/cep", json.dumps(body).encode(), headers)
        try:
            reply = json.loads(urllib.request.urlopen(req, timeout=600).read())
        except urllib.error.HTTPError as e:
            reply = {"http_status": e.code, "error": {"message": e.read().decode(errors="replace")[:300]}}
        if raw:
            return reply
        if "error" in reply:
            raise RuntimeError(f"{method}: {json.dumps(reply['error'])[:600]}")
        return reply["result"]


RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail != "" else ""), flush=True)


def summary():
    print(f"{sum(RESULTS)} passed, {len(RESULTS) - sum(RESULTS)} failed", flush=True)
