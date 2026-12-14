#!/usr/bin/env python3
"""Compare one recorded tool turn with equivalent client history and a no-tool control."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import urllib.request

BASE = "http://127.0.0.1:8011"
FACT = "Remember: my city is Pune. Reply OK."
QUESTION = "What is my city? One short line."


def ledger_turn(home, session):
    if not re.fullmatch(r"s_[A-Za-z0-9_]+", session):
        raise ValueError("Unexpected session identifier")
    path = home / "memory" / "sessions" / session / "ledger.jsonl"
    turns = []
    for line in path.read_text(encoding="utf-8").splitlines():
        row = json.loads(line)
        if row["op"] == "snapshot":
            turns = row["ledger"]["turns"]
        elif row["op"] == "turns":
            turns[row["at"]:] = row["turns"]
    if len(turns) != 1 or not turns[0]["steps"]:
        raise ValueError("The seed reply did not record a tool step")
    return turns[0]


def client_steps(turn):
    for index, step in enumerate(turn["steps"]):
        xml = step["call_xml"].strip()
        if not (xml.startswith("<tool_call>") and xml.endswith("</tool_call>")):
            raise ValueError("Unexpected tool record format")
        call = json.loads(xml.removeprefix("<tool_call>").removesuffix("</tool_call>"))
        arguments = call.get("arguments", {})
        if not isinstance(arguments, str):
            arguments = json.dumps(arguments, separators=(",", ":"))
        call_id = f"call_{index + 1}"
        yield {
            "role": "assistant",
            "content": "",
            "tool_calls": [{"id": call_id, "type": "function", "function": {
                "name": call["name"], "arguments": arguments,
            }}],
        }
        yield {"role": "tool", "tool_call_id": call_id, "content": step["result"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--first", default="qwen3-1.7b-iq4xs")
    parser.add_argument("--granite", default="granite31-3b-a800m-iq4xs")
    parser.add_argument("--runs", type=int, default=3)
    args = parser.parse_args()
    home_var = os.environ.get("CLUAIZ_HOME")
    if not home_var:
        parser.error("Set CLUAIZ_HOME to the isolated server home")
    home = Path(home_var).resolve(strict=True)
    if home == (Path.home() / ".cluaiz").resolve():
        parser.error("The owner home is outside this probe")
    if args.runs < 1:
        parser.error("--runs must be positive")
    token = (home / "session.token").read_text(encoding="utf-8").strip()

    def post(path, body):
        request = urllib.request.Request(BASE + path, data=json.dumps(body).encode(), headers={
            "Content-Type": "application/json", "Authorization": f"Bearer {token}",
        })
        with urllib.request.urlopen(request, timeout=600) as response:
            return json.load(response)

    def cep(method, params):
        reply = post("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
        if "result" not in reply:
            raise RuntimeError(f"{method} failed: {reply.get('error', {}).get('code')}")
        return reply["result"]

    def chat(model, messages, **options):
        return post("/v1/chat/completions", {
            "model": model, "temperature": 0, "max_tokens": 200, "stream": False,
            "messages": messages, **options,
        })

    evidence_missing = False
    for run in range(1, args.runs + 1):
        session = cep("sessions.create", {})["id"]
        chat(args.first, [{"role": "user", "content": FACT}], session_id=session, history="engine")
        try:
            turn = ledger_turn(home, session)
            steps = list(client_steps(turn))
        except (OSError, ValueError, KeyError) as error:
            print(json.dumps({"run": run, "status": "no comparable ledger turn", "reason": str(error)}))
            evidence_missing = True
            continue
        saved = cep("sessions.messages", {"session_id": session})["messages"]
        history = [{"role": row["sender"], "content": row["text"]} for row in saved
                   if row["sender"] in {"user", "assistant"}]
        if [row["role"] for row in history] != ["user", "assistant"]:
            print(json.dumps({"run": run, "status": "unexpected message roles"}))
            evidence_missing = True
            continue
        follow = {"role": "user", "content": QUESTION}
        variants = [
            ("ledger", [follow], {"session_id": session, "history": "engine"}),
            ("client", [history[0], *steps, history[1], follow], {}),
            ("control", [*history, follow], {}),
        ]
        for name, messages, options in variants:
            reply = chat(args.granite, messages, return_prompt=True, **options)
            context = reply.get("engine", {}).get("context") or {}
            prompt = context.get("prompt")
            answer = reply["choices"][0]["message"].get("content") or ""
            print(json.dumps({
                "run": run, "variant": name, "first_model": args.first, "model": args.granite,
                "recorded_steps": len(turn["steps"]),
                "ledger_hint_chars": len(turn.get("block", "")),
                "function_names": [step["name"] for step in turn["steps"]],
                "prompt_tokens": context.get("prompt_tokens"),
                "template_dropped": context.get("template_dropped", []),
                "prompt_sha256": hashlib.sha256(prompt.encode()).hexdigest() if prompt else None,
                "fact_in_prompt": FACT in prompt if prompt else None,
                "tool_result_in_prompt": [step["result"] in prompt for step in turn["steps"]] if prompt else [],
                "inline_tool_response": "<tool_response>" in prompt if prompt else None,
                "answer": answer, "answer_contains_pune": bool(re.search(r"\bPune\b", answer, re.I)),
            }), flush=True)
            evidence_missing |= not prompt
    return 1 if evidence_missing else 0


if __name__ == "__main__":
    raise SystemExit(main())
