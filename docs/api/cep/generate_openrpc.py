"""Write or check openrpc.json against rpc.discover from a real isolated Engine server.

Build first with `cargo build --release -p cmd`, then run this script from the repo root.
The default action checks the file; `--write` updates only openrpc.json.
"""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import urllib.error
import urllib.request


DOC = Path(__file__).with_name("openrpc.json")


def refs(value):
    if isinstance(value, dict):
        if isinstance(value.get("$ref"), str):
            yield value["$ref"].rsplit("/", 1)[-1]
        for child in value.values():
            yield from refs(child)
    elif isinstance(value, list):
        for child in value:
            yield from refs(child)


def normalize(discovery):
    for method in discovery["methods"]:
        if isinstance(method.get("params"), list):
            method["params"].sort(key=lambda param: param.get("name", ""))
    schemas = discovery["components"]["schemas"]
    used = set()
    pending = list(refs(discovery["methods"]))
    while pending:
        name = pending.pop()
        if name not in used:
            used.add(name)
            if name in schemas:
                pending.extend(refs(schemas[name]))
    discovery["components"]["schemas"] = {
        name: schema for name, schema in schemas.items() if name in used
    }
    return discovery


def discover(exe, port):
    with tempfile.TemporaryDirectory(prefix="cluaiz-openrpc-") as home:
        env = dict(os.environ, CLUAIZ_HOME=home, CLUAIZ_PORT=str(port), CLUAIZ_HOST="127.0.0.1")
        server = subprocess.Popen([str(exe), "serve"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            base = f"http://127.0.0.1:{port}"
            for _ in range(90):
                if server.poll() is not None:
                    raise RuntimeError("Engine exited before /health answered")
                try:
                    with urllib.request.urlopen(base + "/health", timeout=2):
                        break
                except (OSError, urllib.error.URLError):
                    time.sleep(1)
            else:
                raise RuntimeError("Engine did not answer /health within 90 seconds")
            token = (Path(home) / "session.token").read_text(encoding="utf-8").strip()
            body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "rpc.discover", "params": {}}).encode()
            request = urllib.request.Request(base + "/v1/cep", body, {
                "Content-Type": "application/json", "Authorization": f"Bearer {token}"
            })
            with urllib.request.urlopen(request, timeout=30) as response:
                reply = json.load(response)
            if "error" in reply:
                raise RuntimeError(f"rpc.discover failed: {reply['error']}")
            return normalize(reply["result"])
        finally:
            server.kill()
            server.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=Path("target/release/cluaiz.exe"))
    parser.add_argument("--port", type=int, default=8011)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    if args.port == 8000 or not 1024 <= args.port <= 65535:
        parser.error("use an isolated unprivileged port, never 8000")
    exe = args.exe.resolve()
    if not exe.is_file():
        parser.error(f"executable does not exist: {exe}")
    live = discover(exe, args.port)
    methods = live["methods"]
    automation_count = sum(method["name"].startswith("automations.") for method in methods)
    if not automation_count:
        raise RuntimeError("live rpc.discover has no automations.* methods; use the full cmd server")
    if args.write:
        DOC.write_text(json.dumps(live, indent=2, ensure_ascii=False, sort_keys=True) + "\n", encoding="utf-8")
        print(f"WROTE {DOC}: {len(methods)} methods, {automation_count} automations.*")
    else:
        saved = json.loads(DOC.read_text(encoding="utf-8"))
        if saved != live:
            raise SystemExit("FAIL openrpc.json differs from live rpc.discover; run with --write")
        print(f"PASS openrpc.json matches live rpc.discover: {len(methods)} methods, {automation_count} automations.*")


if __name__ == "__main__":
    main()
