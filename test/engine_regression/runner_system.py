"""What runner_crash.py and runner_speed.py ask of the system: processes, their counters, a hard kill, Ctrl+C.

Linux reads /proc, Windows calls the Win32 functions; nothing to install.
"""
import os, signal, subprocess, sys

WINDOWS = os.name == "nt"

if WINDOWS:
    import ctypes
    from ctypes import wintypes as w

    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    u32 = ctypes.WinDLL("user32", use_last_error=True)

    class Entry(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD), ("heap", ctypes.c_size_t), ("module", w.DWORD), ("threads", w.DWORD),
                    ("parent", w.DWORD), ("priority", w.LONG), ("flags", w.DWORD), ("name", w.WCHAR * 260)]

    class Memory(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak", "working", "a", "b", "c", "d", "pagefile", "e")]

    class Limits(ctypes.Structure):
        """JOBOBJECT_EXTENDED_LIMIT_INFORMATION"""
        _fields_ = [("times", ctypes.c_int64 * 2), ("flags", w.DWORD), ("min", ctypes.c_size_t), ("max", ctypes.c_size_t), ("active", w.DWORD), ("affinity", ctypes.c_size_t),
                    ("priority", w.DWORD), ("scheduling", w.DWORD), ("io", ctypes.c_uint64 * 6), ("memory", ctypes.c_size_t * 4)]

    for name, result, arguments in (
        ("CreateToolhelp32Snapshot", w.HANDLE, (w.DWORD, w.DWORD)), ("Process32FirstW", w.BOOL, (w.HANDLE, ctypes.POINTER(Entry))),
        ("Process32NextW", w.BOOL, (w.HANDLE, ctypes.POINTER(Entry))), ("OpenProcess", w.HANDLE, (w.DWORD, w.BOOL, w.DWORD)), ("CloseHandle", w.BOOL, (w.HANDLE,)),
        ("GetProcessHandleCount", w.BOOL, (w.HANDLE, ctypes.POINTER(w.DWORD))), ("K32GetProcessMemoryInfo", w.BOOL, (w.HANDLE, ctypes.POINTER(Memory), w.DWORD)),
        ("GetProcessTimes", w.BOOL, (w.HANDLE,) + (ctypes.POINTER(ctypes.c_uint64),) * 4), ("WaitForSingleObject", w.DWORD, (w.HANDLE, w.DWORD)),
        ("CreateJobObjectW", w.HANDLE, (w.LPVOID, w.LPCWSTR)), ("SetInformationJobObject", w.BOOL, (w.HANDLE, ctypes.c_int, w.LPVOID, w.DWORD)),
        ("AssignProcessToJobObject", w.BOOL, (w.HANDLE, w.HANDLE)),
    ):
        function = getattr(k32, name)
        function.restype, function.argtypes = result, arguments

    def table():
        """pid -> (parent, threads, program)"""
        snapshot, entry, found = k32.CreateToolhelp32Snapshot(2, 0), Entry(size=ctypes.sizeof(Entry)), {}
        more = k32.Process32FirstW(snapshot, ctypes.byref(entry))
        while more:
            found[entry.pid] = (entry.parent, entry.threads, entry.name.lower())
            more = k32.Process32NextW(snapshot, ctypes.byref(entry))
        k32.CloseHandle(snapshot)
        return found

    class Opened:
        def __init__(self, pid):
            self.pid = pid

        def __enter__(self):
            self.handle = k32.OpenProcess(0x00101000, False, self.pid)  # SYNCHRONIZE, PROCESS_QUERY_LIMITED_INFORMATION
            return self.handle

        def __exit__(self, *_):
            if self.handle:
                k32.CloseHandle(self.handle)

    def alive(pid):
        with Opened(pid) as handle:
            return bool(handle) and k32.WaitForSingleObject(handle, 0) == 0x102

    def children(pid):
        # A program without a window still has a console host; it is no model process
        return [p for p, (parent, _, name) in table().items() if parent == pid and name != "conhost.exe" and alive(p)]

    def is_runner(pid):
        return table().get(pid, (0, 0, ""))[2] == "cluaiz.exe"

    def usage(pid):
        with Opened(pid) as handle:
            memory, handles = Memory(size=ctypes.sizeof(Memory)), w.DWORD()
            k32.K32GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.size)
            k32.GetProcessHandleCount(handle, ctypes.byref(handles))
        return {"rss_mb": memory.working >> 20, "threads": table()[pid][1], "files": handles.value}

    def busy_seconds(pid):
        with Opened(pid) as handle:
            times = [ctypes.c_uint64() for _ in range(4)]
            k32.GetProcessTimes(handle, *map(ctypes.byref, times))
        return (times[2].value + times[3].value) / 1e7

    def kill(pid):
        os.kill(pid, signal.SIGTERM)  # TerminateProcess, as the Task Manager does

    def interrupt(pid):
        """Ctrl+C in the console of that process, sent by a helper that joins it. False when the process is ending already"""
        code = ("import ctypes,sys,time;k=ctypes.WinDLL('kernel32',use_last_error=True);k.FreeConsole();"
                "ok=k.AttachConsole(int(sys.argv[1])) and k.SetConsoleCtrlHandler(None,True) and k.GenerateConsoleCtrlEvent(0,0);time.sleep(.2);sys.exit(0 if ok else ctypes.get_last_error() or 1)")
        done = subprocess.run([sys.executable, "-c", code, str(pid)], creationflags=subprocess.CREATE_NO_WINDOW)
        return done.returncode == 0

    #: The flags of the App's start of the Engine
    START = {"creationflags": subprocess.CREATE_NO_WINDOW}

    def job_of(process):
        """A job that ends the process when the returned handle closes, as the App makes one"""
        job, limits = k32.CreateJobObjectW(None, None), Limits(flags=0x2000)
        assert k32.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)), ctypes.get_last_error()
        assert k32.AssignProcessToJobObject(job, int(process._handle)), ctypes.get_last_error()
        return job

    def close(handle):
        k32.CloseHandle(handle)

    def windows():
        """Every top-level window: (process, class, title). A session without a desktop has them too, unseen"""
        found = set()

        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def each(window, _):
            pid, name, title = w.DWORD(), ctypes.create_unicode_buffer(200), ctypes.create_unicode_buffer(200)
            u32.GetWindowThreadProcessId(window, ctypes.byref(pid))
            u32.GetClassNameW(window, name, 200)
            u32.GetWindowTextW(window, title, 200)
            found.add((pid.value, name.value, title.value))
            return True

        u32.EnumWindows(each, 0)
        return found

else:
    START = {}

    def _stat(pid):
        return open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()

    def alive(pid):
        try:
            return _stat(pid)[0] != "Z"
        except (FileNotFoundError, ProcessLookupError):
            return False

    def _parent(pid):
        try:
            return int(_stat(pid)[1])
        except (FileNotFoundError, ProcessLookupError):
            return None

    def children(pid):
        return [int(p) for p in os.listdir("/proc") if p.isdigit() and _parent(p) == pid]

    def is_runner(pid):
        try:
            return b"runner" in open(f"/proc/{pid}/cmdline", "rb").read().split(b"\0")
        except (FileNotFoundError, ProcessLookupError):
            return False

    def usage(pid):
        status = dict(line.split(":", 1) for line in open(f"/proc/{pid}/status"))
        return {"rss_mb": int(status["VmRSS"].split()[0]) // 1024, "threads": int(status["Threads"]), "files": len(os.listdir(f"/proc/{pid}/fd"))}

    def busy_seconds(pid):
        times = _stat(pid)
        return (int(times[11]) + int(times[12])) / os.sysconf("SC_CLK_TCK")

    def kill(pid):
        os.kill(pid, signal.SIGKILL)

    def interrupt(pid):
        os.kill(pid, signal.SIGINT)
        return True
