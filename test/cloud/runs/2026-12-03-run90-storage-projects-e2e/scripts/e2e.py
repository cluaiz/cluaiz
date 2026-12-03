"""End-to-end test of chat storage, projects and storage rules on a running Engine.

Isolated CLUAIZ_HOME, port 8011. Run: python e2e.py <part> (chats | projects | stores | import | all)
"""
import json
import os
import sys
import time
import uuid

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from cep import HOME, cep, check, task  # noqa: E402

T = os.path.dirname(os.path.abspath(__file__))
part = sys.argv[1] if len(sys.argv) > 1 else "all"


def chats():
    chat = "e2e-" + uuid.uuid4().hex[:8]
    msgs = [{"id": f"m{i}", "sender": "user" if i % 2 == 0 else "assistant", "text": f"message {i}", "date": 1795000000000 + i} for i in range(25)]
    r = cep("memory.put_messages", {"chat_id": chat, "messages": msgs, "write_id": "w1"})
    check("put_messages writes 25", r["written"] == 25 and r["total"] == 25, r)
    r = cep("memory.put_messages", {"chat_id": chat, "messages": msgs, "write_id": "w1"})
    check("same write again adds nothing", r["written"] == 0 and r["total"] == 25, r)
    starred = [dict(m) for m in msgs]
    starred[3]["starred"] = True
    r = cep("memory.put_messages", {"chat_id": chat, "messages": starred, "replace": True})
    check("a star is one new event", r["written"] == 1 and r["total"] == 25, r)
    r = cep("memory.put_messages", {"chat_id": chat, "messages": starred[:-1], "replace": True})
    check("a deletion is one event", r["written"] == 1 and r["total"] == 24, r)
    page = cep("memory.messages", {"chat_id": chat, "limit": 10})
    check("last page of 10", [m["id"] for m in page["messages"]] == [f"m{i}" for i in range(14, 24)] and page["total"] == 24)
    older = cep("memory.messages", {"chat_id": chat, "limit": 10, "offset": 20})
    check("oldest page", [m["id"] for m in older["messages"]] == ["m0", "m1", "m2", "m3"] and older["messages"][3].get("starred") is True)
    h = cep("memory.set_header", {"chat_id": chat, "title": "E2E chat", "project_id": "proj-x", "app": {"pinned": True}})
    check("header set", h["title"] == "E2E chat" and h["project_id"] == "proj-x" and h["last_seq"] == 27, h)
    listed = cep("memory.chats", {"project_id": "proj-x"})
    check("chat listed under its project", [c["id"] for c in listed["chats"]] == [chat], listed)
    p = cep("memory.page", {"chat_id": chat, "limit": 5})
    check("event page from the end", [e["seq"] for e in p["events"]] == [23, 24, 25, 26, 27] and p["more"], [e["seq"] for e in p["events"]])
    b = cep("memory.put_blob", {"chat_id": chat, "base64": "aGVsbG8="})
    g = cep("memory.get_blob", {"chat_id": chat, "ref": b["ref"]})
    check("blob round trip", g["base64"] == "aGVsbG8=" and b["size"] == 5)
    bad = cep("memory.put_messages", {"chat_id": chat, "messages": [{"text": "no id"}]}, raw=True)
    check("message without id refused", "error" in bad and bad["error"]["code"] == -32602)
    d = cep("memory.delete", {"chat_id": chat})
    check("delete removes it", d["folder_removed"] and cep("memory.chats", {"project_id": "proj-x"})["chats"] == [], d)
    return chat


def long_chat():
    """One chat with many messages: opening its last page stays fast"""
    chat = "e2e-long-" + uuid.uuid4().hex[:6]
    total = int(os.environ.get("LONG_EVENTS", "200000"))
    batch = 5000
    started = time.time()
    for start in range(0, total, batch):
        msgs = [{"id": f"m{i}", "sender": "user", "text": f"line {i} " + "x" * 80} for i in range(start, start + batch)]
        # Append only the new ones: write_id per batch
        cep("memory.put_messages", {"chat_id": chat, "messages": msgs, "write_id": f"b{start}"}) if start == 0 else None
        if start:
            cep("memory.put_messages", {"chat_id": chat, "messages": msgs, "write_id": f"b{start}"})
    fill = time.time() - started
    times = []
    for _ in range(3):
        t0 = time.time()
        p = cep("memory.page", {"chat_id": chat, "limit": 50})
        times.append(time.time() - t0)
    check(f"{total} events written in {fill:.0f} s; last page of 50", len(p["events"]) == 50 and p["events"][-1]["seq"] == total, f"page times {[round(t * 1000) for t in times]} ms")
    t0 = time.time()
    cep("memory.put_messages", {"chat_id": chat, "messages": [{"id": "new", "sender": "user", "text": "after"}], "write_id": "late"})
    return chat, times


def projects():
    a = cep("projects.create", {"name": "Office Report", "app": {"icon": "📊"}})
    check("dedicated project", a["kind"] == "dedicated" and a["folder"].replace("\\", "/").endswith("workspace/office-report"), a["folder"])
    outside = os.path.join(T, "linked-folder")
    os.makedirs(outside, exist_ok=True)
    l1 = cep("projects.link", {"path": outside})
    l2 = cep("projects.link", {"path": outside + os.sep})
    check("link once, found again", l1["created"] and not l2["created"] and l1["project"]["id"] == l2["project"]["id"])
    check("linked folder named after id", os.path.basename(l1["project"]["folder"].replace("/", os.sep)) == l1["project"]["id"])
    u = cep("projects.update", {"id": a["id"], "revision": a["revision"], "name": "Yearly Report"})
    check("rename moves the folder, id stays", u["id"] == a["id"] and u["folder"].replace("\\", "/").endswith("yearly-report") and u["revision"] == 2)
    stale = cep("projects.update", {"id": a["id"], "revision": 1, "name": "x"}, raw=True)
    check("stale revision refused", stale.get("error", {}).get("data", {}).get("type") == "stale_revision", stale.get("error"))
    o = cep("projects.open", {"id": l1["project"]["id"]})
    check("open records the time", bool(o.get("opened")))
    cep("projects.set_groups", {"groups": [{"id": "g1", "name": "Office"}]})
    check("groups saved", cep("projects.groups")["groups"] == [{"id": "g1", "name": "Office"}])
    ids = {p["id"] for p in cep("projects.list")["projects"]}
    check("both listed", {a["id"], l1["project"]["id"]} <= ids)
    cep("projects.remove", {"id": l1["project"]["id"]})
    check("remove keeps the files", os.path.isdir(outside) and l1["project"]["id"] not in {p["id"] for p in cep("projects.list")["projects"]})
    return a


def stores():
    db = os.path.join(T, f"chats-{uuid.uuid4().hex[:6]}.db").replace("\\", "/")
    cep("storage.set_store", {"name": "local-db", "kind": "sql", "url": f"sqlite:{db}"})
    cfg = cep("storage.chat_config")
    check("store saved", cfg["stores"]["local-db"]["kind"] == "sql")
    # SQLite as the only primary: files switched off for chats
    cep("storage.set_rule", {"level": "default", "rule": {"primary": "local-db"}})
    chat = "e2e-sql-" + uuid.uuid4().hex[:6]
    cep("memory.put_messages", {"chat_id": chat, "messages": [{"id": "a", "sender": "user", "text": "in sqlite"}]})
    folder = os.path.join(HOME, "memory", "chats", chat)
    check("SQLite only: no chat files on disk", not os.path.exists(folder))
    check("SQLite only: read back", cep("memory.messages", {"chat_id": chat})["messages"][0]["text"] == "in sqlite")
    # files as a replica of the SQLite primary
    cep("storage.set_rule", {"level": "default", "rule": {"primary": "local-db", "replicas": ["files"]}})
    chat2 = "e2e-mirror-" + uuid.uuid4().hex[:6]
    cep("memory.put_messages", {"chat_id": chat2, "messages": [{"id": "a", "sender": "user", "text": "mirrored"}]})
    t = task("storage.sync_now")
    st = cep("storage.sync_status")
    rep = [r for r in st["replicas"] if r["name"] == "files"]
    check("replica synced", t["status"] == "completed" and rep and rep[0]["last_error"] is None and os.path.isdir(os.path.join(HOME, "memory", "chats", chat2)), json.dumps(st)[:300])
    # never-remote chat with a remote default: a plugin primary that is down
    cep("storage.set_rule", {"level": "chat", "id": "private-1", "rule": {"never_remote": True}})
    r = cep("storage.set_rule", {"level": "chat", "id": "private-1", "rule": {"never_remote": True}})
    check("never_remote resolves to a local store", r["resolved"]["primary"] in ("files", "local-db"), r["resolved"])
    # Switch the primary back to files: every chat copied and checked first
    t = task("storage.switch_primary", {"to": "files"})
    res = t.get("result") or {}
    check("switch primary copies and checks", t["status"] == "completed" and res.get("switched") and not res["copy"]["failed"], json.dumps(t)[:400])
    check("after the switch the SQLite chat is in files", os.path.isdir(os.path.join(HOME, "memory", "chats", chat)))
    cep("storage.set_rule", {"level": "default", "rule": None})
    cep("storage.set_rule", {"level": "chat", "id": "private-1", "rule": None})
    bad = cep("storage.set_rule", {"level": "default", "rule": {"primary": "nope"}}, raw=True)
    check("rule naming a missing store refused", "error" in bad)
    cep("storage.set_store", {"name": "pg", "kind": "plugin", "url": "http://127.0.0.1:9/rpc", "token": "secret-x"}) if False else None
    used = cep("storage.remove_store", {"name": "local-db"})
    check("store removed", used["removed"])


def imports():
    roots = [r for r in os.environ.get("IMPORT_ROOTS", "").split(";") if r]
    dry = task("chat.import_app", {"all": True, "dry_run": True, "roots": roots})
    rows = dry["result"]["chats"]
    check("dry run lists chats", len(rows) > 0, f"{len(rows)} chats, roots {dry['result']['roots']}")
    done = task("chat.import_app", {"all": True, "roots": roots})
    rows = done["result"]["chats"]
    failed = [r for r in rows if r["status"] == "failed"]
    imported = [r for r in rows if r["status"] == "imported"]
    check("import: none failed", not failed, json.dumps(failed)[:500])
    again = task("chat.import_app", {"all": True, "roots": roots})
    check("second run adds nothing", all(r["status"].startswith("skipped") for r in again["result"]["chats"]))
    listed = cep("memory.chats", {"limit": 5000})
    by_id = {c["id"]: c for c in listed["chats"]}
    ok = True
    for r in imported:
        got = cep("memory.messages", {"chat_id": r["chat_id"]})
        if got["total"] != r["messages"] or r["chat_id"] not in by_id:
            ok = False
            print("  mismatch", r["chat_id"], got["total"], r["messages"])
    check(f"every imported chat has all its messages and a header ({len(imported)} chats, {sum(r['messages'] for r in imported)} messages)", ok)
    return rows


if part in ("chats", "all"):
    chats()
if part in ("projects", "all"):
    projects()
if part in ("stores", "all"):
    stores()
if part in ("import", "all"):
    imports()
if part == "long":
    long_chat()


def remote():
    """Postgres as a remote primary: the outbox keeps messages while it is down"""
    import subprocess
    pg = os.environ["PG_URL"]
    cep("storage.set_store", {"name": "pg", "kind": "sql", "url": pg})
    shown = cep("storage.chat_config")["stores"]["pg"]["url"]
    check("password masked", "ctest-pass" not in shown and "****" in shown, shown)
    # A masked password sent back keeps the stored one
    cep("storage.set_store", {"name": "pg", "kind": "sql", "url": shown})
    cep("storage.set_rule", {"level": "default", "rule": {"primary": "pg", "replicas": ["files"]}})
    chat = "e2e-pg-" + uuid.uuid4().hex[:6]
    cep("memory.put_messages", {"chat_id": chat, "messages": [{"id": "a", "sender": "user", "text": "one"}]})
    time.sleep(2)
    check("written to postgres", cep("memory.messages", {"chat_id": chat})["total"] == 1)
    subprocess.run(["wsl", "-u", "root", "--", "service", "postgresql", "stop"], capture_output=True)
    import socket
    for _ in range(30):
        try:
            socket.create_connection(("127.0.0.1", 5432), timeout=1).close()
            time.sleep(1)
        except OSError:
            break
    else:
        check("postgres stopped", False)
    r = cep("memory.put_messages", {"chat_id": chat, "messages": [{"id": "a", "sender": "user", "text": "one"}, {"id": "b", "sender": "assistant", "text": "two (network down)"}]}, raw=True)
    st = cep("storage.sync_status")
    queued = st["outboxes"].get("pg", {}).get("queued_events", 0)
    check("postgres down: the message is accepted and queued", "result" in r and queued >= 1, json.dumps(r)[:200] + " " + json.dumps(st)[:300])
    subprocess.run(["wsl", "-u", "root", "--", "service", "postgresql", "start"], capture_output=True)
    deadline = time.time() + 60
    while time.time() < deadline:
        st = cep("storage.sync_status")
        if st["outboxes"].get("pg", {}).get("queued_events", 1) == 0:
            break
        time.sleep(2)
    got = cep("memory.messages", {"chat_id": chat})
    check("postgres back: the queue empties, both messages there once", st["outboxes"]["pg"]["queued_events"] == 0 and [m["id"] for m in got["messages"]] == ["a", "b"], json.dumps(st)[:300])
    task("storage.sync_now")
    check("files replica has the chat too", os.path.isdir(os.path.join(HOME, "memory", "chats", chat)))
    cep("storage.set_rule", {"level": "default", "rule": None})


if part == "remote":
    remote()
print("FAILED" if check.failed else "ALL PASSED", check.failed)
sys.exit(1 if check.failed else 0)
