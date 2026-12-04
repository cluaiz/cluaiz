"""Run 101 test 5: storage modes through the Engine on the VM (isolated home, port 8011).
MODE=mirror|remote|remote_cache|mongo; storage.json is written by run101.sh before the Engine starts.
Postgres (database cluaiz_e2e) and MongoDB (database cluaiz_e2e) are stopped and started with systemctl."""
import json, os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check  # noqa: E402
MODE = os.environ["MODE"]; IDLE = 4
folder = lambda s: os.path.join(HOME, "memory", "sessions", s)  # noqa: E731

def sh(cmd):
    return subprocess.run(cmd, shell=True, capture_output=True, text=True).stdout.strip()
def pgq(sql):
    out = sh(f"PGPASSWORD=cluaiz psql -h 127.0.0.1 -U cluaiz -d cluaiz_e2e -tAc \"{sql}\" 2>&1")
    return out.splitlines()[-1] if out else ""
def mq(js):
    out = sh(f"mongosh --quiet mongodb://127.0.0.1/cluaiz_e2e --eval '{js}' 2>&1")
    return out.splitlines()[-1] if out else ""
def svc(name, action):
    sh(f"sudo systemctl {action} {name}")
def count(s, text=None):
    if MODE == "mongo":
        q = f'{{session_id: "{s}"' + (f', body: /{text}/' if text else "") + "}"
        return mq(f"db.cluaiz_events.countDocuments({q})")
    return pgq(f"SELECT count(*) FROM cluaiz_events WHERE session_id='{s}'" + (f" AND body LIKE '%{text}%'" if text else ""))
def wait(fn, want, secs=60):
    for _ in range(secs):
        v = fn()
        if v == want: return v
        time.sleep(1)
    return fn()
def put(s, ids):
    return cep("sessions.put_messages", {"session_id": s, "messages": [{"id": f"m{i}", "sender": "user", "text": f"message {i} {MODE}"} for i in ids]})
db = "mongod" if MODE == "mongo" else "postgresql"
s = f"s_mode_{MODE}"
import atexit
svc(db, "start"); time.sleep(2)
atexit.register(lambda: svc(db, "start"))  # a failed check never leaves the database stopped

put(s, range(5))
if MODE == "mirror":
    check("mirror: files primary has the session", os.path.isfile(os.path.join(folder(s), "events.jsonl")))
    check("mirror: replica Postgres catches up", wait(lambda: count(s), "5") == "5", count(s))
    svc(db, "stop"); put(s, range(10)); time.sleep(3)
    st = cep("storage.sync_status", {}); print("sync_status while down:", json.dumps(st)[:600])
    check("mirror: writes keep working with the replica down", len(cep("sessions.page", {"session_id": s})["events"]) == 10)
    svc(db, "start"); time.sleep(3); print("sync_now:", json.dumps(cep("storage.sync_now", {}))[:300])
    check("mirror: replica catches up after being down", wait(lambda: count(s), "10", 120) == "10", count(s))
    print("sync_status after:", json.dumps(cep("storage.sync_status", {}))[:600])
else:
    check(f"{MODE}: events reach the database", wait(lambda: count(s), "5") == "5", count(s))
    svc(db, "stop"); time.sleep(2)
    t = time.time(); put(s, range(7)); print(f"{MODE}: append with the database down took {time.time()-t:.2f}s")
    ob = os.path.join(HOME, "memory", "outbox")
    print("outbox files:", sh(f"find {ob} -type f | sed 's#{HOME}##'"))
    check(f"{MODE}: the event waits in the outbox on disk", "pending" in sh(f"find {ob} -type f"))
    r = cep("sessions.page", {"session_id": s}, raw=True); print(f"{MODE}: read while down:", json.dumps(r)[:300])
    svc(db, "start")
    check(f"{MODE}: outbox sends once the database is back", wait(lambda: count(s), "7", 120) == "7", count(s))
    if MODE == "remote_cache":
        check("remote_cache: local copy while used", os.path.isdir(folder(s)) and len(os.listdir(folder(s))) > 0)
        time.sleep(IDLE * 3 + 4)
        check("remote_cache: copy goes after cache_idle_seconds", not os.path.exists(folder(s)) or not os.listdir(folder(s)), os.listdir(folder(s)) if os.path.isdir(folder(s)) else "gone")
        ev = cep("sessions.page", {"session_id": s})["events"]
        check("remote_cache: reading brings it back from the database", len(ev) == 7 and os.path.isdir(folder(s)))
    if MODE == "remote":
        check("remote: no local session log", not os.path.isfile(os.path.join(folder(s), "events.jsonl")))
# records: users, orgs, activity reach the database of the default rule
print("orgs.create:", json.dumps(cep("orgs.create", {"name": f"Org {MODE}", "org_id": f"org_{MODE}"}, raw=True))[:200])
put(f"s_mode_{MODE}_tmp", [0]); print("delete:", cep("sessions.delete", {"session_id": f"s_mode_{MODE}_tmp"}, raw=True))
def recs():
    if MODE == "mongo":
        return mq('JSON.stringify(db.cluaiz_records.distinct("kind"))')
    return pgq("SELECT string_agg(DISTINCT kind, ',' ORDER BY kind) FROM cluaiz_records")
time.sleep(5)
for _ in range(70):
    r = recs()
    if "org" in r and "user" in r: break
    time.sleep(1)
print("record kinds:", r)
check(f"{MODE}: user and org records reach the database", "org" in r and "user" in r, r)
check(f"{MODE}: activity records reach the database", "activity" in r, r)
print("FAILED", check.failed)
