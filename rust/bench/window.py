"""Looks at the windows of a running copy: `window.py <process id> <picture.png> [class]`. Works while they are covered."""
import ctypes, sys
from ctypes import wintypes as w
from PIL import Image

ctypes.windll.shcore.SetProcessDpiAwareness(2)
user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
for f, r, a in [(user.GetWindowDC, w.HDC, [w.HWND]), (gdi.CreateCompatibleDC, w.HDC, [w.HDC]), (gdi.CreateCompatibleBitmap, w.HBITMAP, [w.HDC, ctypes.c_int, ctypes.c_int]),
                (gdi.SelectObject, w.HGDIOBJ, [w.HDC, w.HGDIOBJ]), (user.PrintWindow, w.BOOL, [w.HWND, w.HDC, w.UINT]), (gdi.GetDIBits, ctypes.c_int, [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]),
                (user.GetWindowThreadProcessId, w.DWORD, [w.HWND, ctypes.POINTER(w.DWORD)]), (user.GetWindowRect, w.BOOL, [w.HWND, ctypes.POINTER(w.RECT)])]:
    f.restype, f.argtypes = r, a


def windows(pid):
    found = []

    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def each(h, _):
        p = w.DWORD()
        user.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid:
            name, title, r = ctypes.create_unicode_buffer(80), ctypes.create_unicode_buffer(200), w.RECT()
            user.GetClassNameW(h, name, 80), user.GetWindowTextW(h, title, 200), user.GetWindowRect(h, ctypes.byref(r))
            found.append((h, name.value, title.value, bool(user.IsWindowVisible(h)), (r.left, r.top, r.right, r.bottom)))
        return True
    user.EnumWindows(each, 0)
    return found


def picture(h):
    r = w.RECT()
    user.GetWindowRect(h, ctypes.byref(r))
    width, height = r.right - r.left, r.bottom - r.top
    dc = user.GetWindowDC(h)
    memory, bitmap = gdi.CreateCompatibleDC(dc), gdi.CreateCompatibleBitmap(dc, width, height)
    gdi.SelectObject(memory, bitmap)
    user.PrintWindow(h, memory, 2)
    info = (ctypes.c_int32 * 10)(40, width, -height, 1 | 32 << 16)
    data = ctypes.create_string_buffer(width * height * 4)
    gdi.GetDIBits(memory, bitmap, 0, height, data, info, 0)
    return Image.frombuffer("RGB", (width, height), data, "raw", "BGRX", 0, 1)


if __name__ == "__main__":
    wanted = sys.argv[3] if len(sys.argv) > 3 else "GameTextReader.Main"
    for found in windows(int(sys.argv[1])):
        if found[1].startswith("GameTextReader"):
            print(found)
            if found[1] == wanted and found[3]:
                picture(found[0]).save(sys.argv[2])
