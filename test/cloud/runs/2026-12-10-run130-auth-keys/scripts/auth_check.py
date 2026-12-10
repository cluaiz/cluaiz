import json, sys, pathlib, urllib.request, urllib.error
home = pathlib.Path(sys.argv[1])
S = next(home.rglob("session.token")).read_text().strip()
B = "http://127.0.0.1:8011"

def req(path, key, method=None, params=None):
    data = None if method is None else json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}).encode()
    r = urllib.request.Request(B + path, data=data, headers={"Content-Type": "application/json"})
    if key: r.add_header("Authorization", "Bearer " + key)
    try:
        with urllib.request.urlopen(r) as resp: return resp.status, json.loads(resp.read() or b"{}")
    except urllib.error.HTTPError as e: return e.code, None

c = lambda key: req("/v1/cep", key, "models.list")[0]
print("auth OFF: no key", c(None), "| wrong key", c("sk-cluaiz-wrong000000"), "| session", c(S))
K = req("/v1/cep", S, "tokens.create", {"name": "ci-bot"})[1]["result"]["token"]
print("auth ON: key", c(K), "| no key", c(None))
r = req("/v1/cep", S, "tokens.revoke", {"token": "ci-bot"})[1]["result"]
print("revoke last: api_auth_required", r["api_auth_required"], "keys", len(r["tokens"]))
print("after revoke: revoked key", c(K), "| no key", c(None), "| session", c(S), "| health with revoked key", req("/health", K)[0])
