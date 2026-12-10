import sys, pathlib
sys.argv=[sys.argv[0], sys.argv[1]]
exec(open("auth_check.py").read().split("c = lambda")[0])
K = pathlib.Path(sys.argv[1]).parent.joinpath("auth-k").read_text().strip()
c = lambda key: req("/v1/cep", key, "models.list")[0]
print("auth ON: key", c(K), "| no key", c(None), "| wrong key", c("sk-cluaiz-wrong000000"), "| session", c(S))
r = req("/v1/cep", S, "tokens.revoke", {"token": "ci-bot"})[1]["result"]
print("revoke last: api_auth_required", r["api_auth_required"], "keys", len(r["tokens"]))
print("after revoke: revoked key", c(K), "| no key", c(None), "| session", c(S))
