"""Memory and threads of the program at rest with different voices: `memory.py <exe> [voice name ...]`. An empty name picks the default."""
import ctypes, json, os, subprocess, sys, tempfile, time
from ctypes import wintypes as w
from pathlib import Path


class Memory(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak_ws", "ws", "a", "b", "c", "d", "commit", "peak_commit", "private")]


def memory(pid):
    k = ctypes.windll.kernel32
    k.OpenProcess.restype = ctypes.c_void_p
    handle, m = ctypes.c_void_p(k.OpenProcess(0x1010, False, pid)), Memory()
    m.size = ctypes.sizeof(m)
    k.K32GetProcessMemoryInfo(handle, ctypes.byref(m), m.size)
    k.CloseHandle(handle)
    return round(m.ws / 2**20, 1), round(m.private / 2**20, 1)


def threads(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {pid}).Threads.Count"], capture_output=True, text=True).stdout
    return int(out)


if __name__ == "__main__":
    for voice in sys.argv[2:] or [""]:
        folder = Path(tempfile.mkdtemp(prefix="gtr-memory-"))
        (folder / "config.json").write_text(json.dumps({"voice": voice, "window": {"width": 1375, "height": 875}}))
        p = subprocess.Popen([sys.argv[1], "--settings", str(folder / "config.json"), "--no-integrations", "--silent"])
        try:
            time.sleep(float(os.environ.get("SETTLE", 4)))
            ws, private = memory(p.pid)
            print(f"{voice or 'default':32} working set {ws:6} MB  private {private:6} MB  threads {threads(p.pid)}", flush=True)
        finally:
            p.kill()
