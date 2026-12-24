"""Checks what only works on a real desktop: shortcuts, the box overlay, captures behind our own window, the icon beside
the clock, closing and quitting. Silent; uses its own settings. `desktop_windows.py [exe]`"""
import ctypes, json, subprocess, sys, tempfile, time
from ctypes import wintypes as w
from pathlib import Path

here = Path(__file__).parent
sys.path.insert(0, str(here))
import window

exe = sys.argv[1] if len(sys.argv) > 1 else str(here / "../target/release/GameTextReader.exe")
pictures = here / "data/real"
pictures.mkdir(parents=True, exist_ok=True)
user, shell = ctypes.windll.user32, ctypes.windll.shell32
folder = Path(tempfile.mkdtemp(prefix="gtr-windows-"))
settings, logfile = folder / "config.json", folder / "ocr_debug.log"
GAME = (60, 420, 1240, 340)
box = [GAME[0] + 20, GAME[1] + 190, GAME[0] + GAME[2] - 20, GAME[1] + GAME[3] - 10]
settings.write_text(json.dumps({
    "volume": 10, "voice": "Microsoft David Desktop", "ocr": {"debug_logging": True}, "desktop": {"knows_tray": True},
    "window": {"width": 1120, "height": 680, "x": 120, "y": 200, "state": "normal"},
    "hotkeys": {"fixed": "Ctrl+Alt+Shift+F13", "snippet": "Ctrl+Alt+Shift+F14", "read_again": "", "auto_read": ""},
    "capture_profiles": [{"id": "a", "name": "Fake game", "capture_area": {"box": box}}], "selected_capture_profile": "a"}), encoding="utf-8")
failed = 0


def check(what, ok, detail=""):
    global failed
    failed += not ok
    print(("ok    " if ok else "FAIL  ") + what + (f"  {detail}" if detail and not ok else ""), flush=True)


def until(test, seconds=4):
    end = time.time() + seconds
    while time.time() < end:
        found = test()
        if found:
            return found
        time.sleep(0.03)
    return test()


def find(kind):
    return next((f for f in window.windows(app.pid) if f[1] == "GameTextReader." + kind), None)


def log():
    return logfile.read_text(encoding="utf-8") if logfile.exists() else ""


def text():
    """The text in the program's window, read like a screen reader would."""
    script = f". '{here / 'drive.ps1'}'; [Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Text (Find-App {app.pid}) 'Text'"
    return subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], capture_output=True, encoding="utf-8").stdout.strip()


def press(hwnd, message, x, y):
    user.PostMessageW(hwnd, message, 1 if message != 0x0202 else 0, (y & 0xFFFF) << 16 | x & 0xFFFF)


class IconId(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("window", w.HWND), ("id", w.UINT), ("guid", ctypes.c_byte * 16)]


def icon_exists(hwnd):
    me, r = IconId(ctypes.sizeof(IconId), hwnd, 1), w.RECT()
    return shell.Shell_NotifyIconGetRect(ctypes.byref(me), ctypes.byref(r)) == 0


app = subprocess.Popen([exe, "--settings", str(settings), "--silent"])
game = None
try:
    main = until(lambda: (m := find("Main")) and m[3] and m)
    check("the window opens", bool(main))
    hwnd = main[0]
    check("the icon beside the clock exists", until(lambda: icon_exists(hwnd)))
    line = "The gate opens only once a year. Are you ready to go?"
    game = subprocess.Popen([sys.executable, str(here / "fake_game.py"), *map(str, GAME), str(folder / "game"), "900", "30"])
    until(lambda: (folder / "game").exists() and "complete" in (folder / "game").read_text(encoding="utf-8"), 8)
    # Bring our window over the box, which it now covers.
    user.SetWindowPos(hwnd, -1, 0, 0, 0, 0, 0x13)
    time.sleep(0.4)
    user.PostMessageW(hwnd, 0x0312, 0, 0)
    until(lambda: "Text recognised" in log())
    check("the box is read although our window covers it", text() == line, repr(text()))
    until(lambda: "Finished" in log(), 8)

    user.PostMessageW(hwnd, 0x0312, 1, 0)
    overlay = until(lambda: (o := find("Overlay")) and o[3] and o)
    check("the snippet overlay opens", bool(overlay))
    time.sleep(0.4)
    window.picture(overlay[0]).save(pictures / "overlay.png")
    ox, oy = overlay[4][0], overlay[4][1]
    count = log().count("Text recognised")
    (l, t, r, b) = box
    press(overlay[0], 0x0201, l - ox, t - oy)
    for i in range(1, 9):
        press(overlay[0], 0x0200, l - ox + (r - l) * i // 8, t - oy + (b - t) * i // 8)
    press(overlay[0], 0x0202, r - ox, b - oy)
    check("a snippet is read when the button is released", until(lambda: log().count("Text recognised") > count))
    check("the overlay is gone", until(lambda: not find("Overlay")))
    check("the snippet has the right text", text() == line, repr(text()))

    script = f". '{here / 'drive.ps1'}'; Press-Control (Find-App {app.pid}) 'Change'"
    pressed = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], capture_output=True, encoding="utf-8", errors="replace")
    check("the button for the box can be pressed", pressed.returncode == 0, pressed.stderr[:200])
    overlay = until(lambda: (o := find("Overlay")) and o[3] and o)
    check("the box editor opens", bool(overlay))
    time.sleep(0.3)
    window.picture(overlay[0]).save(pictures / "overlay-edit.png")
    user.PostMessageW(overlay[0], 0x0100, 0x27, 0)  # right arrow: one pixel
    user.PostMessageW(overlay[0], 0x0100, 0x0D, 0)
    until(lambda: not find("Overlay"))
    moved = until(lambda: json.loads(settings.read_text(encoding="utf-8"))["capture_profiles"][0]["capture_area"]["box"] == [l + 1, t, r + 1, b])
    check("the moved box is saved", moved, settings.read_text(encoding="utf-8")[:300])

    user.SetWindowPos(hwnd, -2, 0, 0, 0, 0, 0x13)
    user.PostMessageW(hwnd, 0x0010, 0, 0)
    check("closing keeps the program beside the clock", until(lambda: not find("Main")[3]) and app.poll() is None and icon_exists(hwnd))
    game.kill()
    game.wait()
    time.sleep(0.3)
    user.PostMessageW(hwnd, 0x0312, 3, 0)
    notice = until(lambda: next((f for f in window.windows(app.pid) if f[1] == "GameTextReader.Float" and f[3]), None))
    if notice:
        time.sleep(0.15)
        window.picture(notice[0]).save(pictures / "notice.png")
    check("a switch made with a shortcut is shown over the game", bool(notice))
    said = subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", f". '{here / 'drive.ps1'}'; Show-Controls $A::FromHandle([IntPtr]{notice[0]})"], capture_output=True, encoding="utf-8", errors="replace").stdout if notice else ""
    check("the message says what happened", "Auto-Read is on" in said, said)
    check("the message goes away by itself", until(lambda: not next((f for f in window.windows(app.pid) if f[1] == "GameTextReader.Float"), None), 6))
    user.PostMessageW(hwnd, user.RegisterWindowMessageW("GameTextReader.Show"), 0, 0)
    check("starting it again brings the window back", until(lambda: find("Main")[3]))

    user.PostMessageW(hwnd, 0x8002, 0, 0x007B)  # right click on the icon
    menu = until(lambda: next((f for f in window.windows(app.pid) if f[1] == "#32768" and f[3]), None))
    check("the icon has a menu", bool(menu))
    if menu:
        window.picture(menu[0]).save(pictures / "tray-menu.png")
        user.PostMessageW(menu[0], 0x0100, 0x26, 0)  # up: the last entry
        time.sleep(0.2)
        user.PostMessageW(menu[0], 0x0100, 0x0D, 0)
    check("Quit really ends the program", until(lambda: app.poll() is not None, 6))
    check("it ends without an error", app.poll() == 0, app.poll())
    place = (json.loads(settings.read_text(encoding="utf-8")))["window"]
    app = subprocess.Popen([exe, "--settings", str(settings), "--silent", "--no-integrations"])
    again = until(lambda: (m := find("Main")) and m[3] and m)
    check("the window returns to its place", again and list(again[4]) == [place["x"], place["y"], place["x"] + place["width"], place["y"] + place["height"]], (again, place))
    user.ShowWindow(again[0], 3)
    time.sleep(0.5)
    window.picture(again[0]).save(pictures / "maximised.png")
    user.PostMessageW(again[0], 0x0010, 0, 0)
    check("without an icon beside the clock, closing ends the program", until(lambda: app.poll() is not None, 6))
    check("the maximised state is remembered", json.loads(settings.read_text(encoding="utf-8"))["window"] == {**place, "state": "maximized"}, settings.read_text(encoding="utf-8")[:400])
finally:
    if game and game.poll() is None:
        game.kill()
    if app.poll() is None:
        app.kill()  # only the copy started above
print(failed, "failed")
sys.exit(failed)
