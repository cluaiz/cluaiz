"""Check local chat context ownership on a running isolated VM Engine.

Set CLUAIZ_HOME to the test home. Run with the loaded local model ID as
the sole argument. Capture stdout privately and sanitise before recording.
Exit 2 means the client did not observe both requested overlap orders.
"""
import concurrent.futures
import json
import os
from pathlib import Path
import sys
import time
import urllib.request

PROMPTS = {
    "short": "Hi.",
    "long": (
        "Summarize in one concise sentence how database parity testing across SQLite, PostgreSQL, "
        "MariaDB MySQL, and MongoDB alongside outbox replay guarantees durable multi-organisation storage, "
        "clean project rename tracking, and accurate per-request prompt token accounting under concurrency."
    ),
}


def check(rounds):
    counts, windows, plans = {}, {}, {}
    sessions, requests = set(), set()
    inconclusive = False
    for group, order in zip(rounds, [list(PROMPTS), list(PROMPTS), list(reversed(PROMPTS))], strict=True):
        first, second = (group[key] for key in order)
        if counts:
            inconclusive |= not first["start"] < second["start"] < first["end"]
        for key in order:
            row = group[key]
            reply = row["reply"]
            session, request = row["session"], reply["id"]
            if not session or not request or session in sessions or request in requests:
                raise ValueError("Missing or reused ID")
            sessions.add(session)
            requests.add(request)
            if row["start"] >= row["end"] or not reply["choices"][0]["message"]["content"].strip():
                raise ValueError("Invalid interval or empty answer")
            context = reply["engine"]["context"]
            n = context["prompt_tokens"]
            if type(n) is not int or n <= 0 or n != reply["usage"]["prompt_tokens"] or n != counts.setdefault(key, n):
                raise ValueError(f"{key} prompt count mismatch")
            window = context["n_ctx"], reply["engine"]["load"]["n_ctx"]
            if not 0 < window[0] <= window[1] or windows.setdefault(key, window) != window:
                raise ValueError("Context window mismatch")
            if not reply["context_report"] or reply["context_report"] != row["stored"]:
                raise ValueError("Stored report mismatch")
            protected = reply["context_report"]["plan"]["protected_tokens"]
            if type(protected) is not int or plans.setdefault(key, protected) != protected:
                raise ValueError("Plan belongs to a different prompt")
    if plans["short"] == plans["long"]:
        raise ValueError("Plan baselines do not distinguish the prompts")
    if counts["short"] >= counts["long"]:
        raise ValueError("Baselines do not distinguish the prompts")
    return 2 if inconclusive else 0


def collect(model, post):
    def cep(method, params):
        return post("cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})["result"]

    def chat(key, session):
        body = {"model": model, "session_id": session, "history": "engine",
                "temperature": 0, "max_tokens": 24, "think_mode": "off",
                "messages": [{"role": "user", "content": PROMPTS[key]}]}
        start = time.monotonic_ns()
        reply = post("chat/completions", body)
        return dict(start=start, end=time.monotonic_ns(), session=session, reply=reply)

    rounds = []
    for i, order in enumerate([list(PROMPTS), list(PROMPTS), list(reversed(PROMPTS))]):
        ids = {k: cep("sessions.create", {"title": f"context-{i}-{k}"})["id"] for k in order}
        with concurrent.futures.ThreadPoolExecutor(max_workers=1 if i == 0 else 2) as pool:
            jobs = {k: pool.submit(chat, k, ids[k]) for k in order}
            rows = {k: job.result() for k, job in jobs.items()}
        for row in rows.values():
            row["stored"] = cep("context.report", {
                "chat_id": row["session"], "request_id": row["reply"]["id"]})["context_report"]
        rounds.append(rows)
    return rounds


def main():
    home = Path(os.environ["CLUAIZ_HOME"]).resolve(strict=True)
    if home == (Path.home() / ".cluaiz").resolve():
        raise ValueError("An isolated test home is required")
    token = (home / "session.token").read_text(encoding="utf-8").strip()
    if not token:
        raise ValueError("Empty test token")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())

    def post(path, body):
        req = urllib.request.Request("http://127.0.0.1:8011/v1/" + path, json.dumps(body).encode(),
                                     {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
        with opener.open(req, timeout=300) as response:
            return json.load(response)

    rounds = collect(sys.argv[1], post)
    print(json.dumps(rounds, indent=2).replace(token, "<redacted>"))
    return check(rounds)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


if __name__ == "__main__":
    sys.exit(main())