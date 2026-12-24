"""Counts words that were said twice because the first time they were still being typed ("can can't")."""
import json, re, sys
for path in sys.argv[1:]:
    found = {}
    for run in json.load(open(path, encoding="utf-8")):
        for s in run["scenarios"]:
            for line in s["spoken"]:
                words = re.findall(r"[\w']+", line["text"].lower().replace("\u2019", "'"))
                hits = [f"{a} {b}" for a, b in zip(words, words[1:]) if b.startswith(a) and b != a and len(a) > 1]
                found.setdefault(run["speed"], []).extend(hits)
    for speed, hits in found.items(): print(path, speed, len(hits), hits[:6])
