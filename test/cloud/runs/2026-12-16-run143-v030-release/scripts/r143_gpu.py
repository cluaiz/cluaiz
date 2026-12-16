#!/usr/bin/env python3
"""Run 143 Phase 2 (GPU): CUDA offload, ONNX CUDA speech, serving.slots + 429 Retry-After, 30m soak."""
import base64
import concurrent.futures
import json
import os
import pathlib
import random
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request

BIN = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2]).resolve()
HOME = pathlib.Path(sys.argv[3]).resolve()
SOAK_MINUTES = float(sys.argv[4]) if len(sys.argv) > 4 else 30.0
PORT = 8011
BASE = f"http://127.0.0.1:{PORT}"


def token_of(home: pathlib.Path) -> str:
    return (home / "session.token").read_text(encoding="utf-8").strip()


def start_server(home: pathlib.Path, log_path: pathlib.Path):
    env = {
        "PATH": f"{BIN.parent}:/usr/local/bin:/usr/bin:/bin",
        "HOME": str(pathlib.Path.home()),
        "CLUAIZ_HOME": str(home),
        "CLUAIZ_PORT": str(PORT),
        "CLUAIZ_NONINTERACTIVE": "1",
        "NO_COLOR": "1",
    }
    lf = open(log_path, "w", encoding="utf-8")
    p = subprocess.Popen([str(BIN), "-vv", "serve"], stdout=lf, stderr=subprocess.STDOUT, env=env)
    for _ in range(90):
        if p.poll() is not None:
            lf.close()
            raise RuntimeError(f"server exited early rc={p.returncode}; see {log_path}")
        try:
            with urllib.request.urlopen(f"{BASE}/health", timeout=2) as r:
                if r.status == 200 and (home / "session.token").exists():
                    return p, lf
        except Exception:
            pass
        time.sleep(0.5)
    stop_server(p, lf)
    raise RuntimeError(f"server health timeout: {log_path}")


def stop_server(p, lf):
    if p.poll() is None:
        p.terminate()
        try:
            p.wait(timeout=15)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
    lf.close()


def http_req(path: str, body=None, token=None, timeout=300, method=None, raw_bytes=False):
    data = None if body is None else json.dumps(body).encode("utf-8")
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req_obj = urllib.request.Request(f"{BASE}{path}", data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req_obj, timeout=timeout) as resp:
            payload = resp.read()
            if raw_bytes:
                return {"status": resp.status, "bytes": payload, "headers": dict(resp.headers)}
            return {"status": resp.status, "json": json.loads(payload.decode("utf-8", errors="replace")), "headers": dict(resp.headers)}
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="replace")
        return {"status": e.code, "http_error": e.code, "body": raw, "headers": dict(e.headers)}
    except Exception as e:
        return {"exc": repr(e)}


def cep(token: str, method: str, params=None):
    r = http_req("/v1/cep", {"jsonrpc": "2.0", "id": 1, "method": method, "params": params or {}}, token)
    return r.get("json", r)


def rss_mb(pid: int) -> int:
    try:
        for line in open(f"/proc/{pid}/status", encoding="utf-8"):
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) // 1024
    except OSError:
        pass
    return -1


def fd_count(pid: int) -> int:
    try:
        return len(os.listdir(f"/proc/{pid}/fd"))
    except OSError:
        return -1


def vram_mib() -> int:
    try:
        out = subprocess.check_output(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"])
        return int(out.split()[0])
    except Exception:
        return -1


def run_gpu_suite():
    summary = {"sys_info": {}, "speech": {}, "queue_429": {}, "multi_slot_burst": {}, "soak": {}}

    # First configure slots=1, max_queued=1, per_org_max_queued=1 to test HTTP 429 busy + Retry-After cleanly
    p, lf = start_server(HOME, OUT / "gpu_server_1.log")
    try:
        tok = token_of(HOME)
        sys_info = cep(tok, "system.info")
        mlist = cep(tok, "models.list").get("result", [])
        model_ids = [m.get("id") for m in mlist]
        chat_ids = [m.get("id") for m in mlist if m.get("category") == "chat"]
        embed_ids = [m.get("id") for m in mlist if m.get("category") == "embedding"]
        tts_ids = [m.get("id") for m in mlist if m.get("category") == "tts"]
        summary["sys_info"] = sys_info
        summary["models_list"] = model_ids

        # Pick medium GPU chat model + embedding model (strictly by category)
        chat_model = (
            next((m for m in chat_ids if "phi-4" in m.lower() or "qwen3.5-9b" in m.lower() or "4b" in m.lower()), None)
            or next((m for m in chat_ids if "qwen" in m.lower()), None)
            or (chat_ids[0] if chat_ids else None)
        )
        small_model = next((m for m in chat_ids if "0.6b" in m.lower()), None) or chat_model
        embed_model = next((m for m in embed_ids if "bge" in m.lower() or "minilm" in m.lower()), None) or (embed_ids[0] if embed_ids else None)
        summary["selected"] = {"chat_model": chat_model, "small_model": small_model, "embed_model": embed_model}

        # 1. GPU ONNX Speech check (Kokoro & Audio8)
        for label, match in [("kokoro", "kokoro"), ("audio8", "audio8")]:
            m_id = next((m for m in tts_ids if match in m.lower()), None)
            if m_id:
                t0 = time.time()
                body = {"model": m_id, "input": "Cluaiz CUDA speech check on L4 GPU."}
                if label == "kokoro":
                    body["voice"] = "af_heart"
                sp = http_req("/v1/audio/speech", body, tok, timeout=300, raw_bytes=True)
                if "bytes" in sp:
                    raw_b = sp["bytes"]
                    is_riff = raw_b[:4] == b"RIFF"
                    wav_bytes = len(raw_b) if is_riff else 0
                    resp_status = "raw_wav"
                    if not is_riff:
                        try:
                            j = json.loads(raw_b.decode("utf-8", errors="replace"))
                            resp_status = j.get("status")
                            b64 = (j.get("output") or {}).get("audio_data") or (j.get("output") or {}).get("audio")
                            if b64:
                                dec = base64.b64decode(b64)
                                is_riff = dec[:4] == b"RIFF"
                                wav_bytes = len(dec)
                                (OUT / f"gpu_speech_{label}.wav").write_bytes(dec)
                        except Exception as e:
                            resp_status = f"parse_err:{e!r}"
                    else:
                        (OUT / f"gpu_speech_{label}.wav").write_bytes(raw_b)
                    summary["speech"][label] = {
                        "model": m_id, "http_status": sp["status"], "json_status": resp_status,
                        "response_bytes": len(raw_b), "decoded_wav_bytes": wav_bytes,
                        "is_riff": is_riff, "seconds": round(time.time() - t0, 2),
                    }
                else:
                    summary["speech"][label] = {"model": m_id, "error": sp, "seconds": round(time.time() - t0, 2)}
            else:
                summary["speech"][label] = {"status": "NOT_INSTALLED"}

        # 2. HTTP 429 busy + Retry-After test (slots=1, max_queued=1, per_org_max_queued=1)
        if chat_model:
            cfg = cep(tok, "config.set", {"section": "serving", "patch": {
                "slots": 1, "max_queued": 1, "per_org_max_queued": 1, "queue_timeout_seconds": 30
            }})
            summary["queue_429"]["config_set"] = cfg
            # Warm load once so load time doesn't skew concurrency
            _ = http_req("/v1/chat/completions", {
                "model": chat_model, "max_tokens": 8, "temperature": 0, "think_mode": "off",
                "messages": [{"role": "user", "content": "Reply OK."}],
            }, tok, timeout=300)

            barrier = threading.Barrier(10)

            def fire_long(idx):
                barrier.wait(timeout=15)
                return http_req("/v1/chat/completions", {
                    "model": chat_model, "max_tokens": 400, "temperature": 0.7, "think_mode": "off",
                    "messages": [{"role": "user", "content": f"Request {idx}: Write a detailed 400-word explanation of ocean tides and abyssal trenches."}],
                }, tok, timeout=300)

            with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
                results = list(ex.map(fire_long, range(10)))
            statuses = [r.get("status") for r in results]
            r429 = [r for r in results if r.get("status") == 429]
            summary["queue_429"]["statuses"] = statuses
            summary["queue_429"]["got_429"] = len(r429) > 0
            summary["queue_429"]["sample_429"] = {
                "headers": r429[0]["headers"] if r429 else None,
                "body": r429[0]["body"][:300] if r429 else None,
            }

            # 3. Restore serving.slots=8, ctx_per_slot=1024, max_queued=64, per_org_max_queued=16, restart so model reloads with 8 slots!
            summary["multi_slot_config"] = cep(tok, "config.set", {"section": "serving", "patch": {
                "slots": 8, "ctx_per_slot": 1024, "max_queued": 64, "per_org_max_queued": 16, "queue_timeout_seconds": 120
            }})
    finally:
        stop_server(p, lf)

    # Restart cleanly with serving.slots=8 active
    p2, lf2 = start_server(HOME, OUT / "gpu_server_soak.log")
    try:
        tok2 = token_of(HOME)
        if chat_model:
            # 8 concurrent chat turns across shared slots
            def fire_slot(idx):
                t0 = time.time()
                r = http_req("/v1/chat/completions", {
                    "model": chat_model, "max_tokens": 48, "temperature": 0.7, "think_mode": "off",
                    "messages": [{"role": "user", "content": f"Slot user {idx}: give one short fact about ocean tides."}],
                }, tok2, timeout=300)
                return {"status": r.get("status"), "sec": round(time.time() - t0, 2), "ok": "choices" in r.get("json", {})}

            with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
                slot_res = list(ex.map(fire_slot, range(8)))
            summary["multi_slot_burst"] = {
                "slots": 8,
                "ok_count": sum(1 for x in slot_res if x["ok"]),
                "statuses": [x["status"] for x in slot_res],
                "results": slot_res,
            }

        # 4. Mixed Soak (chat stream + tool call + embeddings) with Auth Bearer token!
        if chat_model:
            end_at = time.time() + SOAK_MINUTES * 60.0
            lock = threading.Lock()
            kinds = ("chat", "tool", "embed") if embed_model else ("chat", "tool")
            stats = {k: {"done": 0, "errors": 0} for k in kinds}
            stats["tokens"] = 0
            stats["tool_calls_ok"] = 0
            first_errors = []
            WEATHER = [{"type": "function", "function": {
                "name": "get_weather", "description": "Weather of a city",
                "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]},
            }}]
            CITIES = ["Paris", "Tokyo", "Lima", "Cairo", "Oslo", "Delhi", "Quito", "Perth"]
            soak_log = open(OUT / "soak_timeseries.jsonl", "w", encoding="utf-8")

            def worker(u: int):
                rnd = random.Random(u + 143)
                kind = kinds[u % len(kinds)]
                while time.time() < end_at:
                    n_tok, called = 0, False
                    try:
                        if kind == "chat":
                            body = {
                                "model": chat_model, "stream": True, "temperature": 0.7,
                                "think_mode": "off", "max_tokens": rnd.randint(24, 96),
                                "messages": [{"role": "user", "content": f"Write two crisp sentences about topic {rnd.randint(1, 500)}."}],
                            }
                            req_obj = urllib.request.Request(
                                f"{BASE}/v1/chat/completions", json.dumps(body).encode("utf-8"),
                                {"Content-Type": "application/json", "Authorization": f"Bearer {tok2}"},
                            )
                            with urllib.request.urlopen(req_obj, timeout=300) as resp:
                                for raw_l in resp:
                                    line = raw_l.decode("utf-8", errors="replace").strip()
                                    if line.startswith("data:") and line != "data: [DONE]":
                                        d = json.loads(line[5:])
                                        if "error" in d:
                                            raise RuntimeError(json.dumps(d["error"])[:200])
                                        if ((d.get("choices") or [{}])[0].get("delta") or {}).get("content"):
                                            n_tok += 1
                        elif kind == "tool":
                            r = http_req("/v1/chat/completions", {
                                "model": chat_model, "temperature": 0.3, "think_mode": "off",
                                "max_tokens": 128, "tools": WEATHER,
                                "messages": [{"role": "user", "content": f"What is the weather in {rnd.choice(CITIES)}? Call get_weather."}],
                            }, tok2, timeout=300)
                            if r.get("status") != 200:
                                raise RuntimeError(f"HTTP {r.get('status')}: {str(r.get('body'))[:150]}")
                            d = r["json"]
                            called = bool(d["choices"][0]["message"].get("tool_calls"))
                        else:
                            txt = " ".join(f"Log {rnd.randint(0, 9999)} on {rnd.choice(CITIES)}." for _ in range(rnd.randint(2, 12)))
                            r = http_req("/v1/embeddings", {"model": embed_model, "input": txt}, tok2, timeout=300)
                            if r.get("status") != 200 or not r.get("json", {}).get("data"):
                                raise RuntimeError(f"embed fail: {str(r)[:150]}")
                        with lock:
                            stats[kind]["done"] += 1
                            stats["tokens"] += n_tok
                            if called:
                                stats["tool_calls_ok"] += 1
                    except Exception as e:
                        with lock:
                            stats[kind]["errors"] += 1
                            if len(first_errors) < 20:
                                first_errors.append(f"{kind}: {str(e)[:200]}")

            threads = [threading.Thread(target=worker, args=(u,), daemon=True) for u in range(6)]
            for t in threads:
                t.start()
            t0 = time.time()
            last_tok = 0
            rss_samples, vram_samples, fd_samples = [], [], []
            while any(t.is_alive() for t in threads):
                time.sleep(30)
                with lock:
                    snap = json.loads(json.dumps(stats))
                    errs_head = list(first_errors[:3])
                rmb = rss_mb(p2.pid)
                vmib = vram_mib()
                fds = fd_count(p2.pid)
                if rmb > 0:
                    rss_samples.append(rmb)
                if vmib >= 0:
                    vram_samples.append(vmib)
                if fds >= 0:
                    fd_samples.append(fds)
                row = {
                    "minute": round((time.time() - t0) / 60.0, 2),
                    **{k: snap[k] for k in kinds},
                    "tool_calls_ok": snap["tool_calls_ok"],
                    "chat_tok_per_s": round((snap["tokens"] - last_tok) / 30.0, 2),
                    "rss_mb": rmb,
                    "vram_mib": vmib,
                    "fds": fds,
                    "errors_seen": errs_head,
                }
                soak_log.write(json.dumps(row) + "\n")
                soak_log.flush()
                last_tok = snap["tokens"]
            soak_log.close()

            summary["soak"] = {
                "minutes": SOAK_MINUTES,
                "users": 6,
                "kinds": list(kinds),
                "stats": stats,
                "rss_mb_min_max": [min(rss_samples) if rss_samples else -1, max(rss_samples) if rss_samples else -1],
                "vram_mib_min_max": [min(vram_samples) if vram_samples else -1, max(vram_samples) if vram_samples else -1],
                "fd_min_max": [min(fd_samples) if fd_samples else -1, max(fd_samples) if fd_samples else -1],
                "first_errors": first_errors,
            }
    finally:
        stop_server(p2, lf2)

    (OUT / "gpu_summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print("GPU_SUITE_DONE")


if __name__ == "__main__":
    run_gpu_suite()
