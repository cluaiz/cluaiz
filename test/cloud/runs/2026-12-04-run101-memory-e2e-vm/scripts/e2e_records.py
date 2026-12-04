"""Users, organisations and activity copied to the database store (isolated home, port 8011,
Postgres primary in storage.json). PG_PW: the test roles' password."""
import json
import os
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import cep, check  # noqa: E402

PW = os.environ["PG_PW"]


def psql(sql, user="cluaiz_t94", setting=None):
    pre = f"SET cluaiz.org_id = '{setting}'; " if setting else ""
    out = subprocess.run(["wsl", "--", "bash", "-c", f"PGPASSWORD={PW} psql -h 127.0.0.1 -U {user} -d cluaiz_t94 -tAc \"{pre}{sql}\""], capture_output=True, text=True)
    return out.stdout.strip().splitlines()[-1] if out.stdout.strip() else out.stderr.strip()


def pg(action):
    subprocess.run(["wsl", "-u", "root", "--", "service", "postgresql", action], capture_output=True)


def wait_for(sql, want, seconds=90):
    for _ in range(seconds):
        if psql(sql) == want:
            return True
        time.sleep(1)
    return False


me = cep("users.me", {})
print("me:", json.dumps(me)[:200])
cep("orgs.create", {"org_id": "org_team_a", "name": "Team A"})
cep("sessions.put_messages", {"session_id": "s_rec_1", "messages": [{"id": "m1", "sender": "user", "text": "x"}]})
cep("sessions.delete", {"session_id": "s_rec_1"})  # an activity line: session_deleted
check("user record in Postgres", wait_for("SELECT count(*) FROM cluaiz_records WHERE kind='user' AND id='u_owner'", "1"))
check("org record in Postgres", wait_for("SELECT count(*) FROM cluaiz_records WHERE kind='org' AND id='org_team_a'", "1"))
check("activity line in Postgres", wait_for("SELECT count(*) FROM cluaiz_records WHERE kind='activity' AND body LIKE '%session_deleted%'", "1"))
status = cep("storage.sync_status", {})
check("sync_status shows the records store", any(r["store"] == "pg" and r["last_error"] is None for r in status["records"]), status["records"])

# Postgres down: a new organisation waits and arrives after it is back
pg("stop")
cep("orgs.create", {"org_id": "org_team_b", "name": "Team B"})
time.sleep(3)
pg("start")
check("org made while Postgres was down arrives after it is back", wait_for("SELECT count(*) FROM cluaiz_records WHERE kind='org' AND id='org_team_b'", "1", 120))

# Row level security on records
psql("GRANT SELECT ON cluaiz_records TO cluaiz_reader")
a = psql("SELECT count(*) FROM cluaiz_records WHERE kind='org'", user="cluaiz_reader", setting="org_team_a")
none = psql("SELECT count(*) FROM cluaiz_records", user="cluaiz_reader", setting="org_nobody")
check("RLS: reader of org_team_a sees only its own org record", a == "1", a)
check("RLS: reader of another organisation sees no records", none == "0", none)
print("DONE, failed:", check.failed)
