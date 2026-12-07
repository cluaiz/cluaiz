"""Run 114: every tool of the public registry (cluaiz-tools: 6 plugins, 7 MCP servers, 11 skills) through a
running Engine (isolated home, port 8011): tools.install from the default registry, tools.list, then
tools.call on every plugin function and every exposed MCP function with a small real input, tools.read_file
on every skill's SKILL.md, then tools.remove. An approval_required answer is approved with
approvals.approve and the call is sent again with _meta.approval (as the docs say).
Needs on the machine: uvx and npx for the MCP servers, tesseract for ocr. web-search runs without a key.
Usage: python3 tools_all.py <home>"""
import json
import os
import sys
import time
import urllib.request

HOME = sys.argv[1]
TOKEN = open(os.path.join(HOME, "session.token")).read().strip()
WORK = os.path.join(HOME, "workspace", "tools_work")  # inside the filesystem MCP root (the Engine workspace)
os.makedirs(WORK, exist_ok=True)
open(os.path.join(WORK, "hello.txt"), "w").write("hello from run 114\n")
import subprocess  # noqa: E402
subprocess.run(["git", "init", "-q", WORK])
try:  # an image with text for ocr_read (python3-pil)
    from PIL import Image, ImageDraw, ImageFont
    img = Image.new("L", (600, 120), 255)
    ImageDraw.Draw(img).text((20, 30), "HELLO OCR 114", fill=0, font=ImageFont.load_default(size=48))
    img.save(os.path.join(WORK, "text.png"))
except Exception as ex:
    print("INFO no test image:", ex)
ROWS = []

PLUGINS = {
    "math": [("math_evaluate", {"expression": "2*(3+4)"}, "14"), ("math_convert", {"value": 1, "from": "km", "to": "m"}, "1000")],
    "text": [("text_transform", {"action": "case", "input": "hello world", "case": "upper"}, "HELLO WORLD")],
    "rank": [("rank_documents", {"query": "cat food", "documents": [{"id": "1", "title": "dogs", "content": "dogs bark"}, {"id": "2", "title": "cats", "content": "cats eat fish"}, {"id": "3", "title": "cars", "content": "cars are fast"}], "limit": 1}, "cats")],
    "time": [("time_now", {"timezone": "UTC"}, "20"), ("time_convert", {"time": "2026-12-07T10:00:00", "from_timezone": "UTC", "to_timezone": "Asia/Kolkata"}, "15:30"),
             ("date_calc", {"date": "2026-12-07", "add_days": 3}, "2026-12-10"), ("calendar", {"month": "2026-12"}, "31"),
             ("countdown", {"target": "2030-01-01"}, ""), ("holidays", {"country": "IN", "year": 2026}, "")],
    "web-search": [("web_search", {"query": "llama.cpp github", "max_results": 3}, "llama"), ("web_fetch", {"url": "https://example.com", "max_chars": 2000}, "Example Domain")],
    "ocr": [("ocr_languages", {"action": "list"}, "eng"), ("ocr_read", {"path": "__IMG__"}, "HELLO")],
}
MCP = {
    "everything": [("echo", {"message": "run114"}, "run114"), ("get-sum", {"a": 2, "b": 5}, "7")],
    "filesystem": [("list_directory", {"path": "."}, ""), ("read_text_file", {"path": "__WORK__/hello.txt"}, "hello"),
                   ("write_file", {"path": "__WORK__/w.txt", "content": "x"}, ""), ("get_file_info", {"path": "__WORK__/hello.txt"}, "size"),
                   ("create_directory", {"path": "__WORK__/d"}, ""), ("search_files", {"path": "__WORK__", "pattern": "**/hello*"}, "hello"),
                   ("directory_tree", {"path": "__WORK__"}, "hello"), ("read_multiple_files", {"paths": ["__WORK__/hello.txt"]}, "hello"),
                   ("edit_file", {"path": "__WORK__/w.txt", "edits": [{"oldText": "x", "newText": "y"}], "dryRun": True}, ""),
                   ("copy_file", {"source": "__WORK__/w.txt", "destination": "__WORK__/w2.txt"}, ""),
                   ("move_file", {"source": "__WORK__/w2.txt", "destination": "__WORK__/w3.txt"}, "")],
    "git": [("git_status", {"repo_path": "__WORK__"}, "")],
    "fetch": [("fetch", {"url": "https://example.com", "max_length": 2000}, "Example Domain")],
    "documents": [("convert_to_markdown", {"uri": "file://__WORK__/hello.txt"}, "hello")],
    "context7": [("resolve-library-id", {"libraryName": "react", "query": "react hooks"}, "")],
    "browser": [("agent_browser_open", {"url": "https://example.com"}, ""), ("agent_browser_get_url", {}, "example"),
                ("agent_browser_get_text", {"selector": "h1"}, "Example"), ("agent_browser_close", {}, "")],
}
SKILLS = ["code-reviewer", "code-interpreter", "tool-creator", "learn-cluaiz", "git-assistant", "speech", "github",
          "build-feature", "frontend-design", "deep-research", "workflow-management"]  # video-editor is not in the published registry (2026-12-07)


def cep(method, params, timeout=300):
    body = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    r = urllib.request.Request("http://127.0.0.1:8011/v1/cep", json.dumps(body).encode(),
                               {"Content-Type": "application/json", "Authorization": "Bearer " + TOKEN})
    try:
        return json.loads(urllib.request.urlopen(r, timeout=timeout).read())
    except Exception as ex:
        return {"error": {"code": "transport", "message": str(ex)}}


def call_with_approval(params):
    r = cep("tools.call", params)
    if r.get("error", {}).get("code") == -32003:
        aid = r["error"].get("data", {}).get("approval_id")
        cep("approvals.approve", {"approval_id": aid})
        r = cep("tools.call", dict(params, _meta={"approval": aid}))
        r["approved"] = True
    return r


def row(kind, name, fn, ok, detail):
    ROWS.append({"kind": kind, "tool": name, "fn": fn, "ok": ok, "detail": detail[:300]})
    print(("PASS " if ok else "FAIL ") + f"{kind}/{name}/{fn}  [{detail[:240]}]", flush=True)


def sub(v):
    return json.loads(json.dumps(v).replace("__WORK__", WORK).replace("__IMG__", os.path.join(WORK, "text.png")))


for kind, table in (("plugin", PLUGINS), ("mcp", MCP), ("skill", {s: [] for s in SKILLS})):
    for name, calls in table.items():
        t0 = time.time()
        r = cep("tools.install", {"kind": kind, "name": name}, timeout=900)
        tid = r.get("result", {}).get("task", {}).get("task_id")
        approved = 0
        for _ in range(120):  # tools.install is a task: wait for it; approve the permissions it asks for
            if not tid:
                break
            t = cep("tasks.get", {"task_id": tid}).get("result", {})
            st = (t.get("task") or t).get("status")
            if st in ("working", "input_required", None):
                for a in cep("approvals.list", {}).get("result", {}).get("pending", []):
                    cep("approvals.approve", {"approval_id": a["id"]})
                    approved += 1
            if st not in ("working", "input_required", None):
                r = cep("tasks.result", {"task_id": tid, "wait_ms": 1000})
                break
            time.sleep(1)
        if approved:
            print(f"INFO {kind}/{name}: approved {approved} install question(s)")
        if "error" in r or '"failed"' in json.dumps(r):
            row(kind, name, "install", False, json.dumps(r["error"]))
            continue
        row(kind, name, "install", True, f"{time.time() - t0:.1f} s " + json.dumps(r)[:150])
        if kind == "skill":
            r = cep("tools.read_file", {"kind": "skill", "name": name, "path": "SKILL.md"})
            text = json.dumps(r.get("result", r))
            row(kind, name, "read SKILL.md", "error" not in r and len(text) > 100, f"{len(text)} chars" if "error" not in r else json.dumps(r["error"]))
        for fn, inp, expect in calls:
            t0 = time.time()
            r = call_with_approval({"kind": kind, "name": name, "fn": fn, "input": sub(inp)})
            text = json.dumps(r.get("result", r), ensure_ascii=False)
            ok = "error" not in r and expect in text and '"isError": true' not in text
            row(kind, name, fn, ok, f"{time.time() - t0:.1f} s {'(approved) ' if r.get('approved') else ''}" + (text if ok else json.dumps(r)))

lst = cep("tools.list", {})
print("INFO tools.list:", json.dumps(lst)[:600])
for kind, table in (("plugin", PLUGINS), ("mcp", MCP), ("skill", {s: [] for s in SKILLS})):
    for name in table:
        r = cep("tools.remove", {"kind": kind, "name": name})
        if "error" in r:
            row(kind, name, "remove", False, json.dumps(r["error"]))
json.dump(ROWS, open(os.path.join(HOME, "tools_all.json"), "w"), indent=1)
fails = [r for r in ROWS if not r["ok"]]
print(f"RESULT {len(ROWS) - len(fails)} passed, {len(fails)} failed")
