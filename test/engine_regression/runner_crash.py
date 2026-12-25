"""Crashes of the process that runs the chat model: does the server survive them?

Every case starts its own `cluaiz serve` on an isolated home. With `--isolate on` (`serving.isolate_models`)
the model runs in a child process and every case must pass. With `--isolate off` the model runs inside the
server, the same crash hits the server itself, and the crash cases fail: that is the comparison.

    python3 test/engine_regression/runner_crash.py --exe <cluaiz> --home <copy of a home with models> \
        --model <chat model id> [--isolate on|off] [--port 8121] [--only name,name] [--media-model id] [--other-model id]

The cases `abort_*` and `print` need a debug build (`CLUAIZ_FAULT`, engine/runtime/src/fault.rs). Linux and
Windows (runner_system.py). Never point --home at a home in use.

`slow_client`, `unread_answer`, `unread_limit`, `own_timings` and `unload_unread` need small socket buffers, else the system itself keeps the whole answer. A network of its own has
them without a change to the machine (Linux):

    sudo unshare -n bash -c 'ip link set lo up; sysctl -qw net.ipv4.tcp_wmem="4096 16384 16384"; \
        exec sudo -u "$SUDO_USER" python3 test/engine_regression/runner_crash.py ...'
"""
import argparse, base64, http.client, json, os, signal, socket, struct, subprocess, sys, threading, time, zlib

import runner_system as system

p = argparse.ArgumentParser()
p.add_argument("--exe", required=True)
p.add_argument("--home", required=True)
p.add_argument("--model", required=True)
p.add_argument("--media-model")
p.add_argument("--other-model", help="an embedding model id")
p.add_argument("--isolate", choices=["on", "off"], default="on")
p.add_argument("--port", type=int, default=8121)
p.add_argument("--only", default="")
p.add_argument("--crashes", type=int, default=20)
A = p.parse_args()
assert A.port != 8000 and os.path.abspath(A.home) != os.path.expanduser("~/.cluaiz")
ISOLATED = A.isolate == "on"
SETTINGS = os.path.join(A.home, "config", "settings.json")
BASE = json.load(open(SETTINGS, encoding="utf-8")) if os.path.exists(SETTINGS) else {}
LONG = "Write a very long story about a lighthouse keeper. Do not stop early."


def vram():
    """The memory in use on the first NVIDIA GPU, when there is one"""
    try:
        return {"vram_mb": int(subprocess.run(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout.split()[0])}
    except (FileNotFoundError, IndexError, ValueError):
        return {}


class Server:
    def __init__(self, slots=1, fault=None, n_ctx=None, quiet=False, **serving):
        serving = {**({"isolate_models": True, "crash_limit": 0} if ISOLATED else {}), **serving}
        settings = json.loads(json.dumps(BASE))
        settings["serving"] = {"slots": slots, **serving}
        if n_ctx:
            settings.setdefault("optimization", {})["custom_context_window"] = n_ctx
        json.dump(settings, open(SETTINGS, "w"))
        env = dict(os.environ, CLUAIZ_HOME=A.home, CLUAIZ_PORT=str(A.port), CLUAIZ_HOST="127.0.0.1")
        env.pop("CLUAIZ_FAULT", None)
        if fault:
            env["CLUAIZ_FAULT"] = fault
        self.log = open(os.path.join(A.home, "runner_crash.log"), "ab")
        out = subprocess.DEVNULL if quiet else self.log
        self.process = subprocess.Popen([A.exe, "serve"], env=env, stdin=subprocess.DEVNULL, stdout=out, stderr=out, **system.START)
        self.pid = self.process.pid
        for _ in range(300):
            if self.up():
                return
            time.sleep(0.1)
        raise SystemExit("the server did not start")

    def up(self):
        if self.process.poll() is not None:
            return False
        try:
            c = http.client.HTTPConnection("127.0.0.1", A.port, timeout=5)
            c.request("GET", "/v1/models")
            return c.getresponse().status == 200
        except OSError:
            return False

    def runner(self):
        """The model process, or None"""
        return next((pid for pid in system.children(self.pid) if system.is_runner(pid)), None)

    def victim(self, wait=20):
        """The process that runs the model"""
        if not ISOLATED:
            return self.pid
        end = time.time() + wait
        while time.time() < end:
            if self.runner():
                return self.runner()
            time.sleep(0.005)
        raise AssertionError("no model process")

    def busy_seconds(self):
        """The processor time of the process that runs the model"""
        return system.busy_seconds(self.victim())

    def usage(self):
        return {**system.usage(self.pid), "children": len(system.children(self.pid)), **vram()}

    def stop(self):
        if self.process.poll() is None:
            system.interrupt(self.pid)  # a server that crashes on Windows is held by the crash report and takes none
            try:
                self.process.wait(30)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.log.close()


class Chat(threading.Thread):
    """One streamed answer"""

    def __init__(self, content, max_tokens=400, model=None, read=True, **body):
        super().__init__(daemon=True)
        self.body = {"model": model or A.model, "messages": [{"role": "user", "content": content}], "max_tokens": max_tokens, "stream": True, "temperature": 0,
                     "think_mode": "off", "tools": [], "stream_options": {"include_usage": True}, **body}
        self.text, self.pieces, self.errors, self.broken, self.done, self.status, self.id, self.engine = "", 0, [], None, False, None, None, None
        self.first = threading.Event()
        self.read, self.times = read, []
        self.start()

    def run(self):
        try:
            c = http.client.HTTPConnection("127.0.0.1", A.port, timeout=300)
            if not self.read:
                # A small receive buffer, so that little text fits between the server and a client that does not read
                c.sock = socket.socket()
                c.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
                c.sock.settimeout(300)
                c.sock.connect(("127.0.0.1", A.port))
            c.request("POST", "/v1/chat/completions", json.dumps(self.body), {"content-type": "application/json"})
            r = c.getresponse()
            self.status = r.status
            if r.status != 200:
                self.errors.append(r.read().decode()[:600])
                return
            for line in r:
                while self.first.is_set() and not self.read:
                    time.sleep(0.05)
                line = line.decode().strip()
                if not line.startswith("data:"):
                    continue
                if line == "data: [DONE]":
                    self.done = True
                    break
                event = json.loads(line[5:])
                self.id = self.id or event.get("id")
                self.engine = event.get("engine") or self.engine
                if event.get("error"):
                    self.errors.append(json.dumps(event["error"]))
                for choice in event.get("choices") or []:
                    piece = (choice.get("delta") or {}).get("content") or ""
                    if piece:
                        self.text += piece
                        self.pieces += 1
                        self.times.append(time.time())
                        self.first.set()
        except Exception as error:  # the connection broke: the server is gone
            self.broken = repr(error)
        finally:
            self.ended = time.time()
            self.first.set()

    def end(self, wait=180):
        self.join(wait)
        assert not self.is_alive(), "the stream never ended"
        return self

    def failed_cleanly(self):
        assert self.broken is None, f"the connection broke: {self.broken}"
        assert len(self.errors) == 1, f"{len(self.errors)} errors: {self.errors} text {self.text[:80]!r}"

    def answered(self):
        assert self.broken is None and not self.errors and self.text, f"no answer: {self.status} {self.broken} {self.errors} {self.text!r}"


def works(server):
    assert server.up(), "the server is gone"
    Chat("Say hello.", 16).end().answered()


def kill_stream(server, at_once=1):
    chats = [Chat(f"{LONG} Number {n}.") for n in range(at_once)]
    for chat in chats:
        assert chat.first.wait(120) and chat.pieces, f"no text before the kill: {chat.errors} {chat.broken}"
    system.kill(server.victim())
    for chat in chats:
        chat.end().failed_cleanly()


def case_abort_mid():
    """llama.cpp aborts in the middle of an answer"""
    s = Server(fault="abort_mid")
    yield s
    chat = Chat("FAULT-NOW " + LONG).end()
    chat.failed_cleanly()
    assert chat.pieces >= 1, "no text before the error"
    # A system dialog or crash report would hold the dead process and its client here
    assert chat.ended - chat.times[-1] < 5, f"the error came {chat.ended - chat.times[-1]:.1f} s after the last text"
    print(f"      the error came {1000 * (chat.ended - chat.times[-1]):.0f} ms after the last text")
    works(s)


def case_fault_mid():
    """A write to address 0 in the middle of an answer, as a broken driver does, and Rust's own abort"""
    for fault in ("fault_mid", "rust_abort_mid"):
        s = Server(fault=fault)
        yield s
        chat = Chat("FAULT-NOW " + LONG).end()
        chat.failed_cleanly()
        assert chat.ended - chat.times[-1] < 5, f"{fault}: the error came {chat.ended - chat.times[-1]:.1f} s after the last text"
        print(f"      {fault}: the error came {1000 * (chat.ended - chat.times[-1]):.0f} ms after the last text")
        works(s)
        s.stop()


def case_abort_mid_4_slots():
    """The same with 4 slots: every answer on that model fails, once"""
    s = Server(slots=4, fault="abort_mid")
    yield s
    others = [Chat(f"{LONG} Number {n}.") for n in range(3)]
    for chat in others:
        assert chat.first.wait(120)
    Chat("FAULT-NOW " + LONG).end().failed_cleanly()
    for chat in others:
        chat.end().failed_cleanly()
    works(s)


def case_abort_start():
    """llama.cpp aborts before the first token"""
    s = Server(fault="abort_start")
    yield s
    Chat("FAULT-NOW").end().failed_cleanly()
    works(s)


def case_abort_load():
    """llama.cpp aborts while the model loads"""
    once = os.path.join(A.home, "abort_load")
    open(once, "w").close()
    s = Server(fault="abort_load:" + once)
    yield s
    Chat("Say hello.", 16).end().failed_cleanly()
    assert not os.path.exists(once), "the load never came to the fault"
    works(s)


def case_kill_load():
    """Killed while the model loads"""
    s = Server()
    yield s
    chat = Chat("Say hello.", 16)
    if ISOLATED:
        s.victim()
    time.sleep(0.12)
    assert not chat.first.is_set(), "too late: the model has loaded"
    system.kill(s.victim())
    chat.end().failed_cleanly()
    works(s)


def case_kill_prompt():
    """Killed while a long prompt is read"""
    s = Server()
    yield s
    works(s)
    for wait in (0.6, 0.3, 0.15, 0.08, 0.04):
        chat = Chat(f"Summarise this, wait {wait}. " + " ".join(f"Item {n} costs {n * 7 % 97} coins." for n in range(300)), 32)
        time.sleep(wait)
        if not chat.first.is_set():
            break
        chat.end()  # a fast machine has read it by now
    else:
        raise AssertionError("the prompt was always read before the kill")
    system.kill(s.victim())
    chat.end().failed_cleanly()
    works(s)


def case_kill_stream():
    """Killed in the middle of an answer, 1 slot"""
    s = Server()
    yield s
    kill_stream(s)
    works(s)


def case_kill_stream_4_slots():
    """Killed with 4 answers running on 4 slots"""
    s = Server(slots=4)
    yield s
    kill_stream(s, 4)
    works(s)


def case_other_model():
    """Requests on another model go on while the chat model is killed"""
    if not A.other_model:
        return
    s = Server()
    yield s
    results, stop = [], threading.Event()

    def embed():
        while not stop.is_set() and s.up():
            try:
                c = http.client.HTTPConnection("127.0.0.1", A.port, timeout=60)
                c.request("POST", "/v1/embeddings", json.dumps({"model": A.other_model, "input": "a lighthouse " * 50}), {"content-type": "application/json"})
                r = c.getresponse()
                body = r.read()
                results.append(r.status if r.status != 200 or b"embedding" in body else body)
            except OSError as error:
                results.append(repr(error))

    worker = threading.Thread(target=embed, daemon=True)
    worker.start()
    while not results and s.up():
        time.sleep(0.05)
    kill_stream(s)
    before = len(results)
    while len(results) < before + 3 and worker.is_alive() and s.up():
        time.sleep(0.05)
    stop.set()
    worker.join()
    assert set(results) == {200}, f"{len(results)} requests: {set(results)}"
    print(f"      {len(results)} embedding requests, all answered")
    works(s)


def case_parent_killed():
    """The server is killed: no model process stays behind"""
    s = Server()
    yield s
    chat = Chat(LONG)
    chat.first.wait(120)
    runner = s.victim()
    system.kill(s.pid)
    s.process.wait()
    begun = time.time()
    while system.alive(runner):
        assert time.time() - begun < 5, "the model process outlives the server"
        time.sleep(0.01)
    print(f"      the model process ended {1000 * (time.time() - begun):.0f} ms after the server")


def case_ctrl_c():
    """Ctrl+C: the running answer ends as it does in-process, and nothing stays behind"""
    s = Server()
    yield s
    chat = Chat("Count from 1 to 60.", 200)
    chat.first.wait(120)
    runner = s.victim()
    assert system.interrupt(s.pid), "no Ctrl+C"
    s.process.wait(60)
    chat.end().answered()
    assert chat.done, "the answer was cut"
    assert not system.alive(runner)


def case_app_start():
    """Started as the App does it (Windows): no output, no console, in a job. No window appears, and the job ends both"""
    if not system.WINDOWS:
        return
    seen, stop = set(), threading.Event()

    def watch():
        while not stop.is_set():
            seen.update(system.windows())
            time.sleep(0.005)

    before = system.windows()
    watcher = threading.Thread(target=watch, daemon=True)
    watcher.start()
    # The watcher must be able to see a window that is there for a moment
    subprocess.run([sys.executable, "-c", "import time; time.sleep(.3)"], creationflags=subprocess.CREATE_NEW_CONSOLE)
    assert seen - before, "the watcher does not see the window of a new console"
    print(f"      the watcher sees a console: {sorted(name for _, name, _ in seen - before)}")
    time.sleep(1)
    seen.clear()
    s = Server(fault="abort_mid", quiet=True)
    job = system.job_of(s.process)
    yield s
    Chat("FAULT-NOW " + LONG).end().failed_cleanly()
    works(s)
    chat = Chat(LONG)
    assert chat.first.wait(120) and chat.pieces, chat.errors
    runner = s.victim()
    system.close(job)
    s.process.wait(10)
    begun = time.time()
    while system.alive(runner):
        assert time.time() - begun < 5, "the model process outlives the job of the App"
        time.sleep(0.01)
    stop.set()
    watcher.join()
    assert not seen - before, f"windows: {seen - before}"


def case_unload():
    """Unload and load again; the model process and its memory go"""
    if not ISOLATED:
        return
    s = Server()
    yield s
    works(s)
    runner = s.victim()
    cep(s, "models.unload", {"all": True})
    assert not system.alive(runner), "the process stays after an unload"
    works(s)


def cep(server, method, params):
    c = http.client.HTTPConnection("127.0.0.1", A.port, timeout=60)
    c.request("POST", "/v1/cep", json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}), {"content-type": "application/json"})
    answer = json.loads(c.getresponse().read())
    assert "error" not in answer, answer
    return answer["result"]


def case_stop():
    """Stop ends only its own answer, quickly, with 2 slots"""
    s = Server(slots=2)
    yield s
    works(s)
    stays, stopped = Chat(LONG, 200), Chat(LONG + " Another one.", 2000)
    assert stays.first.wait(60) and stopped.first.wait(60)
    begun = time.time()
    cep(s, "chat.cancel", {"stream_id": stopped.id})
    stopped.end(20)
    took = time.time() - begun
    stays.end().answered()
    assert took < 3 and stays.done, f"{took:.1f} s"
    print(f"      stopped after {1000 * took:.0f} ms")
    works(s)


def small_buffers():
    buffer = 0 if system.WINDOWS else int(open("/proc/sys/net/ipv4/tcp_wmem").read().split()[2])
    assert buffer <= 65536, f"the system keeps {buffer} bytes per connection, more than an answer: start this script as its first lines say"


def idle_after(server, wait):
    """Seconds until the model computes nothing any more"""
    begun = time.time()
    while time.time() - begun < wait:
        busy, at = server.busy_seconds(), time.time() - begun
        time.sleep(1)
        if server.busy_seconds() - busy < 0.05:
            return at
    raise AssertionError(f"the model still computes after {wait} s")


ENDLESS = {"logit_bias": {"1000": 100}}  # one token again and again: such an answer never ends by itself


def case_slow_client():
    """A client that stops reading: the other slot answers at its usual speed, and Stop frees the slot of the slow one"""
    small_buffers()
    s = Server(slots=2, n_ctx=16384)
    yield s
    works(s)
    took, beside = {}, {}
    for read in (True, False):
        beside[read] = Chat(LONG, 7000, read=read, **ENDLESS)
        assert beside[read].first.wait(60) and beside[read].id, f"no text: {beside[read].errors} {beside[read].broken}"
        other = Chat(LONG + " Another one.", 1200, **ENDLESS).end(150)
        other.answered()
        took[read] = 1000 * (other.times[-1] - other.times[0]) / (len(other.times) - 1)
        # Both answers were in the shared steps to the end; one that had ended by itself would be "not found" here
        cep(s, "chat.cancel", {"stream_id": beside[read].id})
        idle = idle_after(s, 20)
    slow = beside[False]
    print(f"      {took[True]:.1f} ms per token beside a client that reads, {took[False]:.1f} beside one that does not; the model was idle {idle:.0f} s after the stop")
    assert took[False] < 1.3 * took[True], took
    works(s)
    slow.read = True
    slow.end(30)
    assert not slow.errors and slow.done, f"{slow.errors} {slow.broken}"


def case_unread_answer():
    """1 slot and a client that stops reading: the model finishes the answer, and a client that reads on gets all of it"""
    small_buffers()
    s = Server(n_ctx=16384)
    yield s
    works(s)
    slow = Chat(LONG, 1500, read=False, **ENDLESS)
    assert slow.first.wait(60) and slow.id, f"no text: {slow.errors} {slow.broken}"
    idle = idle_after(s, 150)
    busy = s.busy_seconds()
    slow.read = True
    slow.end(60).answered()
    busy = s.busy_seconds() - busy
    print(f"      the model was idle after {idle:.0f} s; {slow.pieces} pieces of 1500 tokens read after that in {busy:.1f} s of processor time")
    assert slow.done and slow.pieces > 1400, f"{slow.pieces} pieces"
    assert busy < 2, f"the model had only waited for the client: {busy:.1f} s of processor time after it read on"


def case_unread_limit():
    """A client that stays behind more than serving.max_unread_bytes: only its request ends, with its text and one error"""
    small_buffers()
    s = Server(slots=2, n_ctx=16384, max_unread_bytes=4096)
    yield s
    works(s)
    slow, other = Chat(LONG, 7000, read=False, **ENDLESS), Chat(LONG + " Another one.", 1200, **ENDLESS)
    assert slow.first.wait(60) and slow.id, f"no text: {slow.errors} {slow.broken}"
    other.end(150).answered()
    idle_after(s, 150)
    before = s.usage()
    works(s)
    time.sleep(4)
    after = s.usage()
    assert after["rss_mb"] - before["rss_mb"] < 5, f"{before} {after}"
    slow.read = True
    slow.end(30)
    assert len(slow.errors) == 1 and "max_unread_bytes" in slow.errors[0] and slow.pieces > 100, f"{slow.errors} {slow.pieces} pieces {slow.broken}"
    print(f"      {slow.pieces} pieces and then {slow.errors[0][:110]}")


def case_own_timings():
    """A client that reads on late gets the timings of its own answer, not of one that ended meanwhile"""
    small_buffers()
    s = Server(slots=2, n_ctx=16384)
    yield s
    works(s)
    slow = Chat(LONG, 1500, read=False, **ENDLESS)
    assert slow.first.wait(60) and slow.id, f"no text: {slow.errors} {slow.broken}"
    idle_after(s, 150)
    other = Chat("Say hello.", 20, **ENDLESS).end(60)
    other.answered()
    slow.read = True
    slow.end(60).answered()
    made = [chat.engine["timings"]["predicted_n"] for chat in (slow, other)]
    print(f"      timings of {made[0]} and {made[1]} tokens for answers of 1500 and 20")
    assert abs(made[0] - 1500) <= 1 and abs(made[1] - 20) <= 1, made


def case_unload_unread():
    """An unload while a client is behind with a finished answer: the client still gets all of it"""
    small_buffers()
    s = Server(n_ctx=16384)
    yield s
    works(s)
    slow = Chat(LONG, 1500, read=False, **ENDLESS)
    assert slow.first.wait(60) and slow.id, f"no text: {slow.errors} {slow.broken}"
    idle_after(s, 150)
    unload = threading.Thread(target=cep, args=(s, "models.unload", {"all": True}))
    unload.start()
    time.sleep(1)
    slow.read = True
    slow.end(60).answered()
    unload.join(60)
    print(f"      {slow.pieces} pieces of 1500 tokens")
    assert slow.done and slow.pieces > 1400, f"{slow.pieces} pieces"


def case_print():
    """A native library prints to the standard output while text is sent"""
    s = Server(fault="print")
    yield s
    chat = Chat("FAULT-NOW Count from 1 to 30.", 120).end()
    chat.answered()
    assert chat.done and "stray" not in chat.text, chat.text


def case_many_crashes():
    """Crash after crash: memory, threads and open files of the server stay the same"""
    s = Server()
    yield s
    kill_stream(s)
    works(s)
    before = s.usage()
    for _ in range(A.crashes - 1):
        kill_stream(s)
    works(s)
    after = s.usage()
    print(f"      {A.crashes} crashes: {before} -> {after}")
    assert after["files"] <= before["files"] + 3 and after["threads"] <= before["threads"] + 6 and after["children"] <= 1, (before, after)
    assert after["rss_mb"] <= before["rss_mb"] + 60, (before, after)
    assert after.get("vram_mb", 0) <= before.get("vram_mb", 0) + 60, (before, after)


def case_crash_limit():
    """A model that crashes every time is not started again for a while"""
    s = Server(fault="abort_start", crash_limit=3, crash_pause_seconds=5)
    yield s
    for _ in range(3):
        Chat("FAULT-NOW").end().failed_cleanly()
    refused = Chat("Say hello.", 16).end()
    refused.failed_cleanly()
    assert "in a row" in refused.errors[0], refused.errors
    if ISOLATED:
        assert s.runner() is None, "a process was started in spite of the limit"
    time.sleep(6)
    works(s)


def case_media():
    """A picture goes to the model process; the weights are loaded once"""
    if not A.media_model:
        return
    s = Server()
    yield s
    rows = b"".join(b"\0" + b"\xff\x00\x00" * 64 for _ in range(64))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 64, 64, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
    content = [{"type": "text", "text": "Which colour is this picture? One word."}, {"type": "image_url", "image_url": {"url": "data:image/png;base64," + base64.b64encode(png).decode()}}]
    chat = Chat(content, 30, model=A.media_model).end()
    chat.answered()
    print(f"      answer {chat.text.strip()!r}, server {s.usage()}")
    assert "red" in chat.text.lower(), chat.text
    if ISOLATED:
        if system.WINDOWS:
            assert s.usage()["rss_mb"] < 400, "the server holds model weights too"
        else:
            assert ".gguf" not in open(f"/proc/{s.pid}/maps").read(), "the server holds model weights too"


def still_locked():
    """The reason why the program file cannot be replaced after the server ended, or None"""
    for _ in range(20):
        try:
            open(A.exe, "r+b").close()
            return None
        except OSError as error:
            why = error
            time.sleep(0.1)
    return f"the program file is still in use: {why}"


def main():
    only = set(filter(None, A.only.split(",")))
    results = []
    for name, case in [(n[5:], f) for n, f in globals().items() if n.startswith("case_")]:
        if only and name not in only:
            continue
        steps, server, begun = case(), None, time.time()
        try:
            server = next(steps, None)
            if server is None:
                continue
            for server in steps:
                pass
            verdict = "PASS"
        except AssertionError as error:
            verdict = f"FAIL {str(error)[:300]}"
        finally:
            if server and verdict != "PASS":
                try:
                    server.process.wait(3)  # Windows keeps a crashed process until its report is written
                except subprocess.TimeoutExpired:
                    pass
            gone = server is not None and server.process.poll() is not None
            if server:
                server.stop()
                locked = still_locked()
                if locked and verdict == "PASS":
                    verdict = f"FAIL {locked}"
        results.append(verdict == "PASS")
        print(f"{verdict[:4]} {name} ({time.time() - begun:.0f} s): {case.__doc__}" + ("" if verdict == "PASS" else f"\n      {verdict[5:]}" + ("\n      THE SERVER IS GONE" if gone else "")), flush=True)
    json.dump(BASE, open(SETTINGS, "w"))
    print(f"isolate {A.isolate}: {sum(results)} of {len(results)} passed")
    sys.exit(not all(results))


main()
