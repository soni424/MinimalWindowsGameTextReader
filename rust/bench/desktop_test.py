"""Lets the real program read a stand-in game on the real desktop. Silent; uses its own settings.
`desktop_test.py [normal|fast|instant] [visible|hidden] [voice name]` prints what was read, how fast, and what it cost."""
import ctypes, json, os, subprocess, sys, tempfile, time
from datetime import datetime
from pathlib import Path

here = Path(__file__).parent
speed = sys.argv[1] if len(sys.argv) > 1 else "normal"
visible = len(sys.argv) <= 2 or sys.argv[2] == "visible"
voice = sys.argv[3] if len(sys.argv) > 3 else ""
exe = str(here / "../target/release/GameTextReader.exe")
ctypes.windll.shcore.SetProcessDpiAwareness(2)
sys.path.insert(0, str(here))
import window

GAME = (60, 640, 1240, 340)
box = [GAME[0] + 20, GAME[1] + 190, GAME[0] + GAME[2] - 20, GAME[1] + GAME[3] - 10]
folder = Path(tempfile.mkdtemp(prefix="gtr-desktop-"))
settings = folder / "config.json"
settings.write_text(json.dumps({
    "volume": 10, "voice": voice, "ocr": {"debug_logging": True}, "auto_read": {"speed": speed},
    "window": {"width": 1100, "height": 580, "x": 60, "y": 20, "state": "normal"},
    "hotkeys": {"fixed": "Ctrl+Alt+Shift+F13", "snippet": "Ctrl+Alt+Shift+F14", "read_again": "", "auto_read": "Ctrl+Alt+Shift+F15"},
    "capture_profiles": [{"id": "a", "name": "Fake game", "capture_area": {"box": box}}], "selected_capture_profile": "a"}), encoding="utf-8")
user = ctypes.windll.user32
app = subprocess.Popen([exe, "--settings", str(settings), "--silent"] + ([] if visible else ["--startup"]))


def main_window():
    return next((f for f in window.windows(app.pid) if f[1] == "GameTextReader.Main"), None)


def cpu(pid):
    handle = ctypes.windll.kernel32.OpenProcess(0x1000, False, pid)
    times = [ctypes.c_uint64() for _ in range(4)]
    ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(handle), *[ctypes.byref(t) for t in times])
    ctypes.windll.kernel32.CloseHandle(ctypes.c_void_p(handle))
    return (times[2].value + times[3].value) / 1e7


def threads(pid):
    """Processor seconds of each thread, by name."""
    kernel = ctypes.windll.kernel32
    class Entry(ctypes.Structure):
        _fields_ = [("size", ctypes.c_uint32), ("usage", ctypes.c_uint32), ("id", ctypes.c_uint32), ("owner", ctypes.c_uint32), ("a", ctypes.c_int32), ("b", ctypes.c_int32), ("flags", ctypes.c_uint32)]
    kernel.CreateToolhelp32Snapshot.restype = kernel.OpenThread.restype = ctypes.c_void_p
    shot, e, found = ctypes.c_void_p(kernel.CreateToolhelp32Snapshot(4, 0)), Entry(), {}
    e.size = ctypes.sizeof(Entry)
    more = kernel.Thread32First(shot, ctypes.byref(e))
    while more:
        if e.owner == pid:
            handle = ctypes.c_void_p(kernel.OpenThread(0x0800, False, e.id))
            times, name = [ctypes.c_uint64() for _ in range(4)], ctypes.c_wchar_p()
            kernel.GetThreadTimes(handle, *[ctypes.byref(t) for t in times])
            kernel.GetThreadDescription(handle, ctypes.byref(name))
            found[e.id] = (name.value or "?", (times[2].value + times[3].value) / 1e7)
            kernel.CloseHandle(handle)
        more = kernel.Thread32Next(shot, ctypes.byref(e))
    kernel.CloseHandle(shot)
    return found


result = {"speed": speed, "visible": visible}
try:
    while not main_window():
        time.sleep(0.05)
    time.sleep(2.5)  # voices are loaded
    hwnd = main_window()[0]
    result["shortcuts registered"] = [not user.RegisterHotKey(None, 99, 0x4007, 0x7C + i) for i in range(3)]
    for i in range(3):
        user.UnregisterHotKey(None, 99)
    watcher = subprocess.Popen(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(here / "watch-text.ps1"), "-Id", str(app.pid), "-Out", str(folder / "texts"), "-Seconds", "40"]) if visible else None
    if watcher:
        time.sleep(1.5)
    game = subprocess.Popen([sys.executable, str(here / "fake_game.py"), *map(str, GAME), str(folder / "game")])
    time.sleep(1.5)
    user.PostMessageW(hwnd, 0x0312, 3, 0)
    time.sleep(0.7)
    before, start, threads_before = cpu(app.pid), time.time(), threads(app.pid)
    game.wait(60)
    spent = {}
    for i, (name, used) in threads(app.pid).items():
        used = (used - threads_before.get(i, ("", 0))[1]) / (time.time() - start) * 100
        spent[name] = round(spent.get(name, 0) + used, 2)
    result["cpu by thread"] = {n: u for n, u in sorted(spent.items(), key=lambda x: -x[1]) if u > 0.02}
    result["cpu % of one core"] = round((cpu(app.pid) - before) / (time.time() - start) * 100, 2)
    time.sleep(0.5)
    if watcher:
        watcher.kill()
    # A single capture with the shortcut, while nothing is there to read any more.
    events = [l.rstrip("\n").split("\t") for l in (folder / "game").open(encoding="utf-8")]
    log = [(datetime.strptime(l[:23], "%Y-%m-%d %H:%M:%S.%f").timestamp(), l[25:].strip()) for l in (folder / "ocr_debug.log").open(encoding="utf-8")]
    texts = [l.rstrip("\n").split("\t") for l in (folder / "texts").open(encoding="utf-8")] if visible else []
    result["game was in front"] = [e[2] for e in events if e[1] == "front"]
    lines = []
    begins = [(float(e[0]), e[2]) for e in events if e[1] == "begins"]
    for n, (at, line) in enumerate(begins):
        until = begins[n + 1][0] if n + 1 < len(begins) else at + 99
        complete = next(float(e[0]) for e in events if e[1] == "complete" and e[2] == line)
        found = [t for t, m in log if at <= t < until + 0.4 and m.startswith("Auto-Read found")]
        voice = [t for t, m in log if at <= t < until + 0.4 and m == "The voice started"]
        shown = [t[1] for t in texts if at <= float(t[0]) < until + 0.4]
        lines.append({"line": line, "first words found after begin ms": round((found[0] - at) * 1000) if found else None, "voice after begin ms": round((voice[0] - at) * 1000) if voice else None, "last part found after complete ms": round((found[-1] - complete) * 1000) if found else None, "steps": len(found), "right": line in shown if visible else None, "shown": shown[-1:] if visible and line not in shown else None})
    result["lines"] = lines
    result["log"] = [m for _, m in log if "Status" in m or "Shortcut" in m]
finally:
    hwnd = main_window()
    if hwnd:
        user.PostMessageW(hwnd[0], 0x0111, 0, 0)
    app.kill()  # only the copy started above
    app.wait()
print(json.dumps(result, indent=1, ensure_ascii=False))
