import json, os, sys, time, datetime
sys.argv=[sys.argv[0], sys.argv[1]]
exec(open("live.py").read().split("# 1 plain create")[0])
show("no key, auth required", req("/v1/models")[0:3:2])
cep("tokens.revoke", {"token": "soon"})
r, e = cep("tokens.create", {"name": "soon2", "expires_at": (datetime.datetime.now(datetime.timezone.utc)+datetime.timedelta(seconds=4)).isoformat()}); soon = r["token"]
show("soon before expiry", req("/v1/models", token=soon)[0]); time.sleep(5)
show("soon after expiry", req("/v1/models", token=soon)[0:3:2])
r, e = cep("tokens.rotate", {"token": "soon2", "expires_in_days": 30}); old = soon; new = r["token"]
show("old key after rotate", req("/v1/models", token=old)[0]); show("new key after rotate", req("/v1/models", token=new)[0])
cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": True, "limits": [{"max_requests": 100, "window_seconds": 60}], "failed_auth_per_minute": 12}}})
codes=[req("/v1/models", token="sk-cluaiz-bad%024d" % i)[0] for i in range(14)]
show("14 wrong keys", codes)
s,h,b=req("/v1/models", token="sk-cluaiz-bad"); show("wrong key after limit", (s, {k.lower():v for k,v in h.items()}.get("retry-after"), b.get("code")))
show("session during block", req("/v1/models", token=session)[0])
show("alert kinds", sorted({a["kind"] for a in cep("security.alerts", {"unread_only": True})[0]["alerts"]}))
cep("config.set", {"section": "auth", "patch": {"rate_limit": {"enabled": False}}})
