"""A stand-in for a game: a borderless window with dialogue that appears letter by letter over a moving scene.
`fake_game.py <x> <y> <width> <height> <log> [letters per second] [seconds between lines] [plain|scene] [seconds before the first line]
[font] [pixels]`
The log gets one line per event: time in seconds, event, text."""
import ctypes, random, sys, time, tkinter as tk

LINES = ["The gate opens only once a year. Are you ready to go?",
         "I counted seven lanterns on the bridge, but only six of them were lit.",
         "Nobody told me the captain was already gone.",
         "Take this map. It shows every road between here and the northern lake, and the safest places to rest.",
         "Wait! Someone is behind that door."]
ctypes.windll.shcore.SetProcessDpiAwareness(2)
x, y, width, height = map(int, sys.argv[1:5])
log = open(sys.argv[5], "a", encoding="utf-8", buffering=1)
speed = float(sys.argv[6]) if len(sys.argv) > 6 else 45
pause = float(sys.argv[7]) if len(sys.argv) > 7 else 2.0
before = float(sys.argv[9]) if len(sys.argv) > 9 else 2.5
born = time.time()
scene = len(sys.argv) <= 8 or sys.argv[8] == "scene"
note = lambda event, text="": log.write(f"{time.time():.3f}\t{event}\t{text}\n")

root = tk.Tk()
root.title("Fake game")
root.overrideredirect(True)
root.geometry(f"{width}x{height}+{x}+{y}")
canvas = tk.Canvas(root, width=width, height=height, highlightthickness=0, bg="#20303c")
canvas.pack()
random.seed(4)
hills = [canvas.create_oval(px, height * 0.3, px + 260, height * 1.4, fill=random.choice(["#2c4a3a", "#345844", "#28403a"]), outline="") for px in range(-100, width, 90)] if scene else []
canvas.create_rectangle(0, height * 0.55, width, height, fill="#14181f", outline="")
text = canvas.create_text(40, int(height * 0.62), anchor="nw", fill="#f4f0e4", font=(sys.argv[10] if len(sys.argv) > 10 else "Segoe UI", -int(sys.argv[11]) if len(sys.argv) > 11 else -30), width=width - 80)


def move():
    for i, h in enumerate(hills):
        canvas.move(h, 1 + i % 3, 0)
        if canvas.coords(h)[0] > width:
            canvas.move(h, -width - 300, 0)
    root.after(16, move)


def say(n=0):
    if n == len(LINES):
        note("end")
        root.after(300, root.destroy)
        return
    line, start = LINES[n], time.time()
    note("begins", line)

    def letters():
        count = min(len(line), int((time.time() - start) * speed) + 1)
        canvas.itemconfigure(text, text=line[:count])
        if count < len(line):
            root.after(8, letters)
        else:
            root.update_idletasks()
            note("complete", line)
            root.after(int(pause * 1000), lambda: say(n + 1))
    letters()


def front():
    # Windows only lets the program that got the last input take the front, so make a tiny, harmless one.
    ctypes.windll.user32.mouse_event(1, 0, 0, 0, 0)
    root.focus_force()
    ctypes.windll.user32.SetForegroundWindow(ctypes.windll.user32.GetParent(root.winfo_id()) or root.winfo_id())
    if time.time() - born < before - 0.6:
        root.after(400, front)
        return
    note("front", str(ctypes.windll.user32.GetForegroundWindow() in (root.winfo_id(), ctypes.windll.user32.GetParent(root.winfo_id()))))


move()
root.after(300, front)
root.after(int(before * 1000), say)
root.mainloop()
