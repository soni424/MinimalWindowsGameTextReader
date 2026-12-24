"""Lists what is still read wrongly.  misses.py result.json mode [category ...]"""
import json, sys
from score import DATA, dist, norm
truth = {i["file"]: i for i in json.loads((DATA / "ocr/manifest.json").read_text(encoding="utf-8"))}
for r in json.load(open(sys.argv[1], encoding="utf-8")):
    want, got = norm(truth[r["file"]]["text"]), norm(r["corrected"])
    if r["mode"] == sys.argv[2] and want != got and (len(sys.argv) < 4 or r["category"] in sys.argv[3:]):
        print(f"{r['file']:20} {r.get('variant', ''):12} passes {r['passes']} errors {dist(want, got)}\n   want {want}\n   got  {got}")
