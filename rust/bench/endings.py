"""Compares what was said with what was shown, letter by letter: `endings.py <data folder> <result.json>`"""
import json, re, sys
from pathlib import Path
data, plain = Path(sys.argv[1]) / "auto", lambda s: re.sub(r"\s+", " ", s.replace("\u2019", "'"))
wrong, total = {}, {}
for run in json.load(open(sys.argv[2], encoding="utf-8")):
    for s in run["scenarios"]:
        lines = json.loads((data / s["scenario"] / "timeline.json").read_text(encoding="utf-8"))["expected"]
        total[run["speed"]] = total.get(run["speed"], 0) + len(lines)
        for said, want in zip(s["spoken"], lines):
            if plain(said["text"]) != plain(want["text"]):
                key = (run["speed"], s["scenario"], plain(want["text"])[-22:], plain(said["text"])[-26:])
                wrong[key] = wrong.get(key, 0) + 1
for speed, n in total.items(): print(speed, sum(c for k, c in wrong.items() if k[0] == speed), "of", n, "lines differ")
for key, n in sorted(wrong.items()): print("  ", n, *key, sep="  ")
