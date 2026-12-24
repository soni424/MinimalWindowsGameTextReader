"""Records what the stand-in game really shows, as a scene for `gtr-bench auto`: `record_scene.py <name> [letters per second] [plain|scene] [font] [pixels]`"""
import ctypes, json, subprocess, sys, tempfile, time
from pathlib import Path
from PIL import ImageGrab

here = Path(__file__).parent
ctypes.windll.shcore.SetProcessDpiAwareness(2)
name, speed, look = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else "45", sys.argv[3] if len(sys.argv) > 3 else "scene"
GAME = (60, 640, 1240, 340)
box = (GAME[0] + 20, GAME[1] + 190, GAME[0] + GAME[2] - 20, GAME[1] + GAME[3] - 10)
log = Path(tempfile.mkdtemp(prefix="gtr-record-")) / "game"
game = subprocess.Popen([sys.executable, str(here / "fake_game.py"), *map(str, GAME), str(log), speed, "1.2", look, "1.5", *sys.argv[4:6]])
time.sleep(1.2)
frames, last, started = [], None, time.time()
while game.poll() is None:
    at, image = time.time(), ImageGrab.grab(box, all_screens=True)
    data = image.tobytes()
    if data != last:
        frames.append((at, image))
        last = data
events = [l.rstrip("\n").split("\t") for l in log.open(encoding="utf-8")]
start = float(next(e[0] for e in events if e[1] == "begins")) - 0.5
end = float(next(e[0] for e in events if e[1] == "end")) + 0.4
folder = here / "data/real-scenes/auto" / name
folder.mkdir(parents=True, exist_ok=True)
steps = []
for i, (at, image) in enumerate(f for f in frames if start <= f[0] <= end):
    image.save(folder / f"{i:04}.png")
    steps.append({"t": 0 if i == 0 else round((at - start) * 1000), "file": f"{i:04}.png"})
expected = [{"t": round((float(e[0]) - start) * 1000), "text": e[2]} for e in events if e[1] == "complete"]
(folder / "timeline.json").write_text(json.dumps({"frames": steps, "expected": expected, "end": round((end - start) * 1000)}), encoding="utf-8")
print(name, len(steps), "different pictures,", len(expected), "lines,", round((len(frames) / (time.time() - started))), "pictures a second")
