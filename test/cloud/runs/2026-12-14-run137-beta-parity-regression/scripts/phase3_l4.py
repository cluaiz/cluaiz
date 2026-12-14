import concurrent.futures
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

BIN = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve()
MODELS = pathlib.Path(sys.argv[3]).resolve()
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def fresh_home(path: pathlib.Path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    os.symlink(MODELS, path / "models")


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


def req_raw(path: str, body=None, token=None, timeout=300):
    data = None if body is None else json.dumps(body).encode()
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    r = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, resp.read().decode("utf-8", errors="replace")
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", errors="replace")


def req(path: str, body=None, token=None, timeout=300):
    st, txt = req_raw(path, body, token, timeout=timeout)
    try:
        return json.loads(txt)
    except Exception:
        return {"status": st, "raw": txt}


def cep(token: str, method: str, params=None):
    return req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)


def gpu_mem():
    return subprocess.check_output(
        ["nvidia-smi", "--query-gpu=memory.used,memory.total,utilization.gpu", "--format=csv,noheader"], text=True
    ).strip()


def main():
    home = pathlib.Path.home() / "r137" / "home_l4"
    fresh_home(home)
    out = {"vram_baseline": gpu_mem(), "models_tested": {}, "controls": {}, "switch": {}, "concurrency": {}}

    p, lf = start_server(home, OUT / "l4_server.log")
    try:
        tok = token_of(home)
        models = cep(tok, "models.list").get("result", [])
        out["installed_models"] = [m.get("id") for m in models]

        # 1. Small & Medium models plain + multi-turn + GPU offload check
        for m in ["qwen3-0.6b-gguf-Q4_K_M", "qwen3-1.7b-gguf-Q4_K_M", "qwen3.5-2b-mtp-gguf-Q4_K_M", "qwen4-35b-a3b-gguf-UD-IQ2_XXS"]:
            if m not in out["installed_models"]:
                out["models_tested"][m] = {"status": "BLOCKED", "reason": "not installed"}
                continue
            sid = cep(tok, "sessions.create", {"title": f"l4-{m}"})["result"]["id"]
            t0 = time.time()
            r1 = req("/v1/chat/completions", {
                "model": m, "session_id": sid, "history": "engine",
                "temperature": 0, "max_tokens": 48, "think_mode": "off",
                "messages": [{"role": "user", "content": "Remember secret word: LANTERN. Reply concisely."}],
            }, tok)
            r2 = req("/v1/chat/completions", {
                "model": m, "session_id": sid, "history": "engine",
                "temperature": 0, "max_tokens": 32, "think_mode": "off",
                "messages": [{"role": "user", "content": "What was the secret word?"}],
            }, tok)
            out["models_tested"][m] = {
                "elapsed_s": round(time.time() - t0, 2),
                "vram": gpu_mem(),
                "placement": r1.get("engine", {}).get("load", {}).get("placement"),
                "usage_1": r1.get("usage"),
                "tps_gen": r1.get("usage", {}).get("tokens_per_second"),
                "reply_2": r2.get("choices", [{}])[0].get("message", {}).get("content"),
                "remembered": "LANTERN" in (r2.get("choices", [{}])[0].get("message", {}).get("content") or "").upper(),
            }

        # 2. Thinking on vs off, temperature, max_tokens, tool selection, no unnecessary calls, tool continuation, tool_choice
        m_ctrl = "qwen3-1.7b-gguf-Q4_K_M"
        s_ctrl = cep(tok, "sessions.create", {"title": "l4-controls"})["result"]["id"]
        th_on = req("/v1/chat/completions", {
            "model": m_ctrl, "session_id": s_ctrl, "history": "engine",
            "temperature": 0, "max_tokens": 96, "think_mode": "on",
            "messages": [{"role": "user", "content": "What is 17 * 3?"}],
        }, tok)
        th_off = req("/v1/chat/completions", {
            "model": m_ctrl, "session_id": s_ctrl, "history": "engine",
            "temperature": 0, "max_tokens": 96, "think_mode": "off",
            "messages": [{"role": "user", "content": "What is 17 * 3?"}],
        }, tok)
        max_tok_test = req("/v1/chat/completions", {
            "model": m_ctrl, "temperature": 0, "max_tokens": 6, "think_mode": "off",
            "messages": [{"role": "user", "content": "Write a 100 word story about space."}],
        }, tok)
        weather = {
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "Get current weather for a city",
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
            },
        }
        tc_needed = req("/v1/chat/completions", {
            "model": m_ctrl, "temperature": 0, "max_tokens": 96, "think_mode": "off", "tools": [weather],
            "messages": [{"role": "user", "content": "Check weather in Tokyo using the tool."}],
        }, tok)
        tc_calls = tc_needed.get("choices", [{}])[0].get("message", {}).get("tool_calls") or []
        tc_cont = None
        if tc_calls:
            cid = tc_calls[0]["id"]
            tc_cont = req("/v1/chat/completions", {
                "model": m_ctrl, "temperature": 0, "max_tokens": 64, "think_mode": "off", "tools": [weather],
                "messages": [
                    {"role": "user", "content": "Check weather in Tokyo using the tool."},
                    {"role": "assistant", "tool_calls": tc_calls},
                    {"role": "tool", "tool_call_id": cid, "content": "{\"temp_c\": 18, \"condition\": \"clear\"}"},
                ],
            }, tok)
        tc_unnecessary = req("/v1/chat/completions", {
            "model": m_ctrl, "temperature": 0, "max_tokens": 48, "think_mode": "off", "tools": [weather],
            "messages": [{"role": "user", "content": "What is 5 + 7?"}],
        }, tok)
        tc_none = req("/v1/chat/completions", {
            "model": m_ctrl, "temperature": 0, "max_tokens": 48, "think_mode": "off",
            "tools": [weather], "tool_choice": "none",
            "messages": [{"role": "user", "content": "Check weather in Tokyo."}],
        }, tok)
        tc_req = req("/v1/chat/completions", {
            "model": m_ctrl, "temperature": 0.7, "seed": 42, "max_tokens": 48, "think_mode": "off",
            "tools": [weather], "tool_choice": "required",
            "messages": [{"role": "user", "content": "Weather in Mumbai?"}],
        }, tok)
        tc_req_calls = tc_req.get("choices", [{}])[0].get("message", {}).get("tool_calls") or []
        tc_cont_more_calls = tc_cont.get("choices", [{}])[0].get("message", {}).get("tool_calls") or [] if tc_cont else []

        # Overlapping two-session context report check (request-specific reports stay distinct)
        sa = cep(tok, "sessions.create", {"title": "ctx-overlap-a"})["result"]["id"]
        sb = cep(tok, "sessions.create", {"title": "ctx-overlap-b"})["result"]["id"]

        def run_ctx_chat(sid: str, content: str):
            return req("/v1/chat/completions", {
                "model": m_ctrl, "session_id": sid, "history": "engine",
                "temperature": 0, "max_tokens": 24, "think_mode": "off",
                "messages": [{"role": "user", "content": content}],
            }, tok)

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as ex:
            fa = ex.submit(run_ctx_chat, sa, "Short A.")
            fb = ex.submit(run_ctx_chat, sb, "Longer prompt B with extra words about clouds and storage and GPU testing on L4 hardware.")
            ca, cb = fa.result(), fb.result()
        ra_id, rb_id = ca.get("id"), cb.get("id")
        repa = cep(tok, "context.report", {"chat_id": sa, "request_id": ra_id}) if ra_id else {}
        repb = cep(tok, "context.report", {"chat_id": sb, "request_id": rb_id}) if rb_id else {}
        reps_a = cep(tok, "context.reports", {"chat_id": sa})
        reps_b = cep(tok, "context.reports", {"chat_id": sb})

        # Embeddings search with local cached embedding model
        s_emb = cep(tok, "sessions.create", {"title": "l4-emb"})["result"]["id"]
        emb_put = cep(tok, "embeddings.put_document", {
            "session_id": s_emb, "ref": "l4-doc",
            "text": "Cluaiz L4 GPU test supports CUDA offload and fast token throughput.",
        })
        time.sleep(2.5)
        emb_stat = cep(tok, "embeddings.status", {"session_id": s_emb})
        emb_search = cep(tok, "embeddings.search", {"query": "CUDA offload L4 GPU"})

        out["controls"] = {
            "think_on_reasoning_tokens": th_on.get("usage", {}).get("completion_tokens_details", {}).get("reasoning_tokens"),
            "think_off_reasoning_tokens": th_off.get("usage", {}).get("completion_tokens_details", {}).get("reasoning_tokens"),
            "max_tokens_6_completion": max_tok_test.get("usage", {}).get("completion_tokens"),
            "max_tokens_6_finish": max_tok_test.get("choices", [{}])[0].get("finish_reason"),
            "tool_selected": len(tc_calls),
            "tool_args": tc_calls[0]["function"]["arguments"] if tc_calls else None,
            "tool_continuation_finish": tc_cont.get("choices", [{}])[0].get("finish_reason") if tc_cont else None,
            "tool_continuation_reply": tc_cont.get("choices", [{}])[0].get("message", {}).get("content") if tc_cont else None,
            "tool_continuation_repeated_calls": len(tc_cont_more_calls),
            "unnecessary_tool_calls": len(tc_unnecessary.get("choices", [{}])[0].get("message", {}).get("tool_calls") or []),
            "tool_choice_none_calls": len(tc_none.get("choices", [{}])[0].get("message", {}).get("tool_calls") or []),
            "tool_choice_required_calls": len(tc_req_calls),
            "ctx_overlap_a_id": ra_id,
            "ctx_overlap_b_id": rb_id,
            "ctx_overlap_a_prompt_tok": repa.get("result", {}).get("context_report", {}).get("plan", {}).get("used_tokens"),
            "ctx_overlap_b_prompt_tok": repb.get("result", {}).get("context_report", {}).get("plan", {}).get("used_tokens"),
            "ctx_reports_a": reps_a.get("result", {}).get("reports"),
            "ctx_reports_b": reps_b.get("result", {}).get("reports"),
            "emb_put_ok": "result" in emb_put,
            "emb_status": emb_stat.get("result"),
            "emb_search": emb_search.get("result") or emb_search.get("error"),
        }

        # 3. Context compaction / many-turn test on small n_ctx or long messages
        s_ctx = cep(tok, "sessions.create", {"title": "l4-context"})["result"]["id"]
        long_block = "word " * 300
        for turn_i in range(8):
            r_ctx = req("/v1/chat/completions", {
                "model": "qwen3-0.6b-gguf-Q4_K_M", "session_id": s_ctx, "history": "engine",
                "temperature": 0, "max_tokens": 16, "think_mode": "off",
                "messages": [{"role": "user", "content": f"Turn {turn_i}: {long_block} Reply OK."}],
            }, tok)
        out["context_compaction"] = {
            "last_context": r_ctx.get("engine", {}).get("context"),
            "last_plan_dropped": r_ctx.get("context_report", {}).get("plan", {}).get("messages_over_budget"),
            "needs_compaction": r_ctx.get("context_report", {}).get("plan", {}).get("needs_compaction"),
        }

        # 4. Multi-model switching within one session (1.7B -> 2B-MTP -> 35B-MoE -> 1.7B)
        s_sw = cep(tok, "sessions.create", {"title": "l4-multi-switch"})["result"]["id"]
        sw1 = req("/v1/chat/completions", {
            "model": "qwen3-1.7b-gguf-Q4_K_M", "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Remember code word: PINEAPPLE. Reply OK."}],
        }, tok)
        vram_1 = gpu_mem()
        sw2 = req("/v1/chat/completions", {
            "model": "qwen3.5-2b-mtp-gguf-Q4_K_M", "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "What is my code word?"}],
        }, tok)
        vram_2 = gpu_mem()
        sw3 = req("/v1/chat/completions", {
            "model": "qwen4-35b-a3b-gguf-UD-IQ2_XXS", "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Repeat my code word one more time."}],
        }, tok)
        vram_3 = gpu_mem()
        sw4 = req("/v1/chat/completions", {
            "model": "qwen3-1.7b-gguf-Q4_K_M", "session_id": s_sw, "history": "engine",
            "temperature": 0, "max_tokens": 24, "think_mode": "off",
            "messages": [{"role": "user", "content": "Confirm my code word."}],
        }, tok)
        out["switch"] = {
            "vram_after_1_7b": vram_1,
            "reply_2_mtp": sw2.get("choices", [{}])[0].get("message", {}).get("content"),
            "vram_after_mtp": vram_2,
            "reply_3_moe": sw3.get("choices", [{}])[0].get("message", {}).get("content"),
            "vram_after_moe": vram_3,
            "reply_4_back_1_7b": sw4.get("choices", [{}])[0].get("message", {}).get("content"),
        }

        # 5. Concurrency (4 parallel chats) + Cancellation + Recovery
        def one_chat(i: int):
            return req("/v1/chat/completions", {
                "model": "qwen3-1.7b-gguf-Q4_K_M", "temperature": 0, "max_tokens": 24, "think_mode": "off",
                "messages": [{"role": "user", "content": f"Say C{i}_OK."}],
            }, tok)
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
            conc_res = list(ex.map(one_chat, range(4)))
        out["concurrency"]["parallel_4_ok"] = sum(1 for r in conc_res if "choices" in r)

        # Streaming disconnect cancellation + recovery
        req_stream = urllib.request.Request(
            f"{BASE}/v1/chat/completions",
            data=json.dumps({
                "model": "qwen3-1.7b-gguf-Q4_K_M", "stream": True, "temperature": 0, "max_tokens": 200, "think_mode": "off",
                "messages": [{"role": "user", "content": "Count slowly from 1 to 100 with words."}],
            }).encode(),
            headers={"Content-Type": "application/json", "Authorization": f"Bearer {tok}"},
        )
        with urllib.request.urlopen(req_stream, timeout=60) as sr:
            first_chunk = sr.readline().decode("utf-8", errors="replace")
        time.sleep(1)
        rec_after_cancel = req("/v1/chat/completions", {
            "model": "qwen3-1.7b-gguf-Q4_K_M", "temperature": 0, "max_tokens": 16, "think_mode": "off",
            "messages": [{"role": "user", "content": "Say RECOVERED_OK."}],
        }, tok)
        out["concurrency"]["cancelled_stream_first_chunk"] = first_chunk.strip()
        out["concurrency"]["recovered_after_cancel"] = "choices" in rec_after_cancel
        out["concurrency"]["vram_end"] = gpu_mem()
    finally:
        stop_server(p, lf)

    (OUT / "phase3_l4.json").write_text(json.dumps(out, indent=2), encoding="utf-8")
    print("PHASE3_L4_COMPLETE")


if __name__ == "__main__":
    main()
