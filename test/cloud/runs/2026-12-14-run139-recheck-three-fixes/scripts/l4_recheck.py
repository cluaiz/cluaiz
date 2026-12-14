import concurrent.futures
import json
import pathlib
import subprocess
import sys
import time
import urllib.error
import urllib.request

BIN = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve()
HOME_L4 = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, log_path: pathlib.Path):
    env = {
        "PATH": "/usr/local/cuda/bin:/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(home),
        "CLUAIZ_PORT": str(PORT),
    }
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(60):
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=1) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    raise RuntimeError(f"server failed: {log_path}")


def stop_server(p, lf):
    p.terminate()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    lf.close()


def req(path: str, body=None, token=None, timeout=300):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return json.loads(resp.read())
    except urllib.error.HTTPError as e:
        return {"http_error": e.code, "body": e.read().decode("utf-8", errors="replace")}


def cep(token: str, method: str, params=None):
    return req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def gpu_mem():
    return subprocess.check_output(
        ["nvidia-smi", "--query-gpu=memory.used,memory.total,utilization.gpu", "--format=csv,noheader"],
        text=True,
    ).strip()


def main():
    out = {"vram_start": gpu_mem()}
    p, lf = start_server(HOME_L4, OUT / "l4_server.log")
    try:
        tok = token_of(HOME_L4)
        installed = [m.get("id") for m in cep(tok, "models.list").get("result", [])]
        out["models_list"] = installed

        m_qwen = next((m for m in installed if "qwen" in m.lower() and "1.7" in m.lower()), None)
        m_other = next((m for m in installed if m != m_qwen), None)
        out["selected_qwen_1_7b"] = m_qwen
        out["selected_other"] = m_other
        if not m_qwen or not m_other:
            out["status"] = "BLOCKED"
            (OUT / "l4_recheck.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
            print("L4_RECHECK_BLOCKED_NO_MODELS")
            return

        # 1. Switch Qwen3 1.7B -> Other (Llama 3.2 3B) -> Back to Qwen3 1.7B with explicit recall
        s_sw = cep(tok, "sessions.create", {"title": "l4-switch-recall-1.7b"})["result"]["id"]
        t1 = req("/v1/chat/completions", {
            "model": m_qwen, "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off",
            "messages": [{"role": "user", "content": "Remember my vault passkey is COBALT-77. Reply STORED."}],
        }, tok)
        v1 = gpu_mem()
        t2 = req("/v1/chat/completions", {
            "model": m_other, "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 32, "think_mode": "off",
            "messages": [{"role": "user", "content": "What is my vault passkey?"}],
        }, tok)
        v2 = gpu_mem()
        t3 = req("/v1/chat/completions", {
            "model": m_qwen, "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 48, "think_mode": "off",
            "messages": [{"role": "user", "content": "What was my exact vault passkey from our first message? Reply with just the passkey."}],
        }, tok)
        v3 = gpu_mem()
        t3_text = t3.get("choices", [{}])[0].get("message", {}).get("content") or ""
        out["switch_back_1_7b"] = {
            "turn1_qwen_1_7b": t1.get("choices", [{}])[0].get("message", {}).get("content"),
            "turn1_placement": t1.get("engine", {}).get("load", {}).get("placement"),
            "turn1_vram": v1,
            "turn2_other_model": t2.get("choices", [{}])[0].get("message", {}).get("content"),
            "turn2_placement": t2.get("engine", {}).get("load", {}).get("placement"),
            "turn2_vram": v2,
            "turn3_back_qwen_1_7b": t3_text,
            "turn3_recalled_exact": "COBALT-77" in t3_text.upper(),
            "turn3_placement": t3.get("engine", {}).get("load", {}).get("placement"),
            "turn3_usage": t3.get("usage"),
            "turn3_vram": v3,
        }

        # 2. Concurrent overlapping requests & prompt/token accounting + context reports
        sa = cep(tok, "sessions.create", {"title": "ctx-conc-short"})["result"]["id"]
        sb = cep(tok, "sessions.create", {"title": "ctx-conc-long"})["result"]["id"]

        def run_c(sid: str, content: str):
            return req("/v1/chat/completions", {
                "model": m_qwen, "session_id": sid, "history": "engine",
                "temperature": 0, "max_tokens": 24, "think_mode": "off",
                "messages": [{"role": "user", "content": content}],
            }, tok)

        long_prompt = (
            "Summarize in one concise sentence how database parity testing across SQLite, PostgreSQL, "
            "MariaDB MySQL, and MongoDB alongside outbox replay guarantees durable multi-organisation storage, "
            "clean project rename tracking, and accurate per-request prompt token accounting under concurrency."
        )
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as ex:
            fa = ex.submit(run_c, sa, "Hi.")
            fb = ex.submit(run_c, sb, long_prompt)
            ca, cb = fa.result(), fb.result()

        ra_id, rb_id = ca.get("id"), cb.get("id")
        rep_a = cep(tok, "context.report", {"chat_id": sa, "request_id": ra_id}) if ra_id else {}
        rep_b = cep(tok, "context.report", {"chat_id": sb, "request_id": rb_id}) if rb_id else {}
        reps_a = cep(tok, "context.reports", {"chat_id": sa})
        reps_b = cep(tok, "context.reports", {"chat_id": sb})

        out["overlapping_context"] = {
            "short_id": ra_id,
            "long_id": rb_id,
            "short_usage": ca.get("usage"),
            "long_usage": cb.get("usage"),
            "short_inline_context_report": ca.get("context_report"),
            "long_inline_context_report": cb.get("context_report"),
            "short_cep_report": rep_a.get("result", {}).get("context_report"),
            "long_cep_report": rep_b.get("result", {}).get("context_report"),
            "short_reports_list": reps_a.get("result", {}).get("reports"),
            "long_reports_list": reps_b.get("result", {}).get("reports"),
            "long_prompt_tokens_gt_short": (cb.get("usage", {}).get("prompt_tokens", 0) > ca.get("usage", {}).get("prompt_tokens", 0)),
        }
        out["vram_end"] = gpu_mem()
    finally:
        stop_server(p, lf)

    (OUT / "l4_recheck.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("L4_RECHECK_COMPLETE")


if __name__ == "__main__":
    main()
