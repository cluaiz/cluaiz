"""remote_cache and org columns / row level security on Postgres (isolated home, port 8011).
The server must start with storage.json naming Postgres as the primary with local_cache on and a
short cache_idle_seconds (written by the caller before start). PG_URL is the Engine's URL; the
reader role checks row level security through psql in WSL."""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check  # noqa: E402

IDLE = int(os.environ.get("IDLE", "4"))
PW = os.environ["PG_PW"]
folder = lambda s: os.path.join(HOME, "memory", "sessions", s)  # noqa: E731


def psql(sql, user="cluaiz_t94", setting=None):
    pre = f"SET cluaiz.org_id = '{setting}'; " if setting else ""
    out = subprocess.run(["wsl", "--", "bash", "-c", f"PGPASSWORD={PW} psql -h 127.0.0.1 -U {user} -d cluaiz_t94 -tAc \"{pre}{sql}\""], capture_output=True, text=True)
    return out.stdout.strip().splitlines()[-1] if out.stdout.strip() else out.stderr.strip()


def pg(action):
    subprocess.run(["wsl", "-u", "root", "--", "service", "postgresql", action], capture_output=True)


s = "s_cache_1"
cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": "hello cache"}]})
check("local copy while in use", os.path.isfile(os.path.join(folder(s), "session.json")) or any(f.startswith("events") for f in os.listdir(folder(s))), os.listdir(folder(s)) if os.path.isdir(folder(s)) else None)
check("events in Postgres", psql(f"SELECT count(*) FROM cluaiz_events WHERE session_id='{s}'") not in ("", "0"), psql(f"SELECT count(*) FROM cluaiz_events WHERE session_id='{s}'"))
row = psql(f"SELECT org_id || '|' || owner FROM cluaiz_sessions WHERE session_id='{s}'")
check("org_id and owner columns filled", row == "org_u_owner|u_owner", row)
time.sleep(IDLE * 3 + 2)
check("local copy removed after the session was idle and synced", not os.path.exists(folder(s)) or not os.listdir(folder(s)), os.listdir(folder(s)) if os.path.isdir(folder(s)) else "gone")
ev = cep("sessions.events", {"session_id": s})["events"]
check("opening it again reads it back from Postgres", "hello cache" in json.dumps(ev), [e.get("kind") for e in ev])
check("and the local copy is back", os.path.isdir(folder(s)) and len(os.listdir(folder(s))) > 0)

# Postgres stops mid-session: the copy stays until the database has every event
pg("stop")
cep("sessions.put_messages", {"session_id": s, "messages": [{"id": "m1", "sender": "user", "text": "hello cache"}, {"id": "m2", "sender": "user", "text": "written while the database is down"}]})
time.sleep(IDLE * 3 + 2)
check("copy kept while events wait in the outbox", os.path.isdir(folder(s)) and len(os.listdir(folder(s))) > 0)
pg("start")
for _ in range(40):
    time.sleep(1)
    if psql(f"SELECT count(*) FROM cluaiz_events WHERE session_id='{s}' AND body LIKE '%database is down%'") == "1":
        break
check("outbox sent the event once the database was back", psql(f"SELECT count(*) FROM cluaiz_events WHERE session_id='{s}' AND body LIKE '%database is down%'") == "1")
time.sleep(IDLE * 3 + 2)
check("then the copy was removed", not os.path.exists(folder(s)) or not os.listdir(folder(s)))

# Row level security: another database role sees only its organisation's rows
psql("GRANT SELECT ON cluaiz_sessions, cluaiz_events TO cluaiz_reader")
mine = psql("SELECT count(*) FROM cluaiz_sessions", user="cluaiz_reader", setting="org_u_owner")
other = psql("SELECT count(*) FROM cluaiz_sessions", user="cluaiz_reader", setting="org_someone_else")
none = psql("SELECT count(*) FROM cluaiz_events", user="cluaiz_reader")
check("RLS: reader with org_u_owner sees the session", mine not in ("", "0"), mine)
check("RLS: reader of another organisation sees nothing", other == "0", other)
check("RLS: reader without an organisation sees no events", none == "0", none)
print("DONE, failed:", check.failed)
