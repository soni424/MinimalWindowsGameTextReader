"""Opens a copy of a settings file with the new version, changes one thing and reports what is different afterwards.
The file itself is only read. Prints names of settings, not their content. `migration_test.py <config.json> [exe]`"""
import json, shutil, subprocess, sys, tempfile, time
from pathlib import Path

here = Path(__file__).parent
sys.path.insert(0, str(here))
import window

source = Path(sys.argv[1])
exe = sys.argv[2] if len(sys.argv) > 2 else str(here / "../target/release/GameTextReader.exe")
folder = Path(tempfile.mkdtemp(prefix="gtr-migration-"))
copy = folder / "config.json"
shutil.copyfile(source, copy)
before = json.loads(copy.read_text(encoding="utf-8-sig"))
app = subprocess.Popen([exe, "--settings", str(copy), "--no-integrations", "--silent"])
try:
    time.sleep(3)
    run = lambda script: subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", f". '{here / 'drive.ps1'}'; $app = Find-App {app.pid}; {script}"], capture_output=True, encoding="utf-8", errors="replace")
    shown = run("Press-Control $app 'Voice & shortcuts'; Get-Text $app 'Voice'; 0..5 | ForEach-Object { }; Show-Controls $app | Select-String 'Shortcut for'").stdout
    print("voice shown:", shown.split("\n")[0].strip())
    changed = run("Set-Number $app 'Volume' 33")
    assert changed.returncode == 0, changed.stderr
    time.sleep(0.8)
    main = next(f for f in window.windows(app.pid) if f[1] == "GameTextReader.Main")
    window.user.PostMessageW(main[0], 0x0010, 0, 0)
    app.wait(6)
finally:
    if app.poll() is None:
        app.kill()
after = json.loads(copy.read_text(encoding="utf-8"))


def differences(a, b, path=""):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in a.keys() | b.keys():
            if k not in b: yield f"LOST {path}{k}"
            elif k not in a: yield f"new {path}{k}"
            else: yield from differences(a[k], b[k], f"{path}{k}.")
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b): yield f"CHANGED LENGTH {path[:-1]} {len(a)} -> {len(b)}"
        for i, (x, y) in enumerate(zip(a, b)): yield from differences(x, y, f"{path}{i}.")
    elif a != b and not (isinstance(a, (int, float)) and isinstance(b, (int, float)) and abs(a - b) < 1e-9): yield f"changed {path[:-1]}"


print("profiles", len(before.get("capture_profiles", [])), "rules", len(before.get("ocr", {}).get("replacements", [])), "protected", len(before.get("ocr", {}).get("protected_words", [])))
print("\n".join(sorted(differences(before, after))))
backup = folder / "config.before-rust.json"
print("backup identical to the old file:", backup.exists() and backup.read_bytes() == source.read_bytes())
shutil.rmtree(folder)
