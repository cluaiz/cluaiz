"""Run 101 test 6: failure and recovery (isolated home, port 8011). PHASE selects the step; run101.sh
kills / restarts the Engine and mounts the small disk between steps."""
import glob, json, os, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, PORT, cep, check, token  # noqa: E402
PHASE = os.environ["PHASE"]; MODEL = os.environ.get("MODEL", "qwen3-4b-gguf-Q4_K_M")
folder = lambda s: os.path.join(HOME, "memory", "sessions", *s.split("/"))  # noqa: E731

def chat(s, text):
    body = {"model": MODEL, "session_id": s, "stream": False, "max_tokens": 30, "messages": [{"role": "user", "content": text}]}
    h = {"Content-Type": "application/json"}
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), h), timeout=900).read()

if PHASE == "writer":  # runs until the Engine is killed
    i = 0
    try:
        while True:
            cep("sessions.put_messages", {"session_id": "s_crash", "messages": [{"id": f"c{j}", "sender": "user", "text": "crash " * 400} for j in range(i, i + 200)]})
            i += 200
    except Exception as e:
        print("writer stopped at", i, type(e).__name__)
elif PHASE == "after_crash":
    r = cep("sessions.events", {"session_id": "s_crash", "limit": 5000})
    print("after crash: total", r["total"], "skipped_lines", r["skipped_lines"])
    check("cut line skipped and reported (skipped_lines >= 1)", r["skipped_lines"] >= 1, r["skipped_lines"])
    cep("sessions.put_messages", {"session_id": "s_crash", "messages": [{"id": "after", "sender": "user", "text": "after crash"}]})
    r2 = cep("sessions.page", {"session_id": "s_crash", "limit": 1})["events"][0]
    check("session keeps working after the crash, next seq follows", "after crash" in json.dumps(r2), r2["seq"])
elif PHASE == "diskfull":
    s = "s_full"; err = None; n = 0
    for i in range(400):
        r = cep("sessions.put_messages", {"session_id": s, "messages": [{"id": f"f{j}", "sender": "user", "text": "full " * 1500} for j in range(i * 50, i * 50 + 50)]}, raw=True)
        if "error" in r:
            err = r["error"]; break
        n += 50
    print("disk full after", n, "messages; error:", json.dumps(err)[:400])
    check("a full disk gives an error to the caller", err is not None)
    r = cep("sessions.events", {"session_id": s, "limit": 10}, raw=True)
    print("read after full:", json.dumps(r)[:300])
    check("earlier events stay readable", "result" in r and r["result"]["total"] >= 1, r.get("result", {}).get("total"))
elif PHASE == "kv":
    for s in ["s_kv_a", "s_kv_b", "s_kv_c"]:
        chat(s, "Say hi."); time.sleep(1)
    kv = lambda s: os.path.isdir(os.path.join(folder(s), "kv")) and os.listdir(os.path.join(folder(s), "kv"))  # noqa: E731
    before = {s: bool(kv(s)) for s in ["s_kv_a", "s_kv_b", "s_kv_c"]}
    print("kv before:", before, json.dumps(cep("kv.status", {}))[:400])
    print(cep("config.set", {"section": "kv", "patch": {"max_disk_gb": 0.0001}}))
    chat("s_kv_d", "Say hello."); time.sleep(2)
    after = {s: bool(kv(s)) for s in ["s_kv_a", "s_kv_b", "s_kv_c", "s_kv_d"]}
    print("kv after a turn with max_disk_gb 0.0001:", after, json.dumps(cep("kv.status", {}))[:400])
    check("KV was saved before the limit", all(before.values()), before)
    check("least used KV removed to stay within the limit", not after["s_kv_a"], after)
    check("the log is never removed", all(os.path.isfile(os.path.join(folder(s), "events.jsonl")) for s in after))
    cep("config.set", {"section": "kv", "patch": {"max_disk_gb": 5}})
elif PHASE == "delete":
    s = os.environ.get("SESSION", "s_e2e_agents_101")
    print("before:", sorted(os.path.relpath(p, folder(s)) for p in glob.glob(folder(s) + "/*")))
    r = cep("sessions.delete", {"session_id": s}); print("sessions.delete:", json.dumps(r)[:600])
    check("sessions.delete removes the whole folder (agents, kv, ledger)", not os.path.exists(folder(s)))
    r = cep("sessions.events", {"session_id": s + "/agents/poet"}, raw=True)
    check("the agent session is gone too", "error" in r or r["result"]["total"] == 0, json.dumps(r)[:200])
print("FAILED", check.failed)
