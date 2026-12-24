"""Scores OCR and Auto-Read result files.  score.py ocr a.json [b.json] | score.py auto a.json [b.json]"""
import json, os, re, sys
from collections import defaultdict
from pathlib import Path
DATA = Path(os.environ.get("GTR_DATA", Path(__file__).parent / "data"))


def norm(s): return re.sub(r"\s+", " ", s.replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"').replace("—", "-").replace("–", "-").replace("…", "...")).strip()


def dist(a, b):
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        prev, row[0] = row[0], i
        for j, y in enumerate(b, 1): prev, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, prev + (x != y))
    return row[-1]


def pct(v, q): v = sorted(v); return v[int((len(v) - 1) * q)] if v else 0


def ocr(paths):
    truth = {i["file"]: i for i in json.loads((DATA / "ocr/manifest.json").read_text(encoding="utf-8"))}
    table, totals = defaultdict(dict), {}
    for path in paths:
        rows = json.loads(Path(path).read_text(encoding="utf-8"))
        for mode in dict.fromkeys(r["mode"] for r in rows):
            key = f"{Path(path).stem.split('-')[0]}/{mode}"; per = defaultdict(list); exact = words = bad = 0; ms = []
            for r in (r for r in rows if r["mode"] == mode):
                want, got = norm(truth[r["file"]]["text"]), norm(r["corrected"]); per[r["category"]].append(min(1, dist(want, got) / max(1, len(want)))); exact += want == got
                w, g = want.split(), got.split(); words += len(w); bad += min(len(w), dist(w, g)); ms.append(r["ms"])
            for c, v in per.items(): table[c][key] = sum(v) / len(v) * 100
            n = sum(len(v) for v in per.values()); totals[key] = dict(cer=sum(sum(v) for v in per.values()) / n * 100, wer=bad / words * 100, exact=exact / n * 100, median=pct(ms, .5), p95=pct(ms, .95))
    keys = list(totals); print(f"{'character error %':16}" + "".join(f"{k:>18}" for k in keys))
    for c, row in table.items(): print(f"{c:16}" + "".join(f"{row.get(k, float('nan')):18.1f}" for k in keys))
    for m, label in (("cer", "ALL char err %"), ("wer", "word error %"), ("exact", "exact lines %"), ("median", "median ms"), ("p95", "p95 ms")): print(f"{label:16}" + "".join(f"{totals[k][m]:18.1f}" for k in keys))


def auto(paths):
    for path in paths:
        print(f"\n{Path(path).stem}")
        print(f"{'speed':9}{'scenario':20}{'read':>6}{'missed':>8}{'partial':>9}{'extra':>7}{'starts after ms':>17}{'readings':>10}")
        for run in json.loads(Path(path).read_text(encoding="utf-8")):
            sums = [0, 0, 0, 0]; delays = []
            for s in run["scenarios"]:
                want = json.loads((DATA / "auto" / s["scenario"] / "timeline.json").read_text(encoding="utf-8"))["expected"]; used, partial, extra, own = set(), 0, 0, []
                for line in s["spoken"]:
                    if line["text"].startswith("<"): continue
                    got = norm(line["text"]).lower(); hit = None
                    for i, w in enumerate(want):
                        full = norm(w["text"]).lower()
                        if i not in used and line["t"] >= w["t"] - 60 and dist(full, got) <= max(2, len(full) * .08): hit = i; break
                    if hit is not None: used.add(hit); own.append(line.get("first", line["t"]) - want[hit]["t"])
                    elif any(len(got) < len(norm(w["text"])) and dist(norm(w["text"]).lower()[:len(got)], got) <= max(2, len(got) * .12) for w in want): partial += 1
                    else: extra += 1
                delays += own; row = [len(used), len(want) - len(used), partial, extra]; sums = [a + b for a, b in zip(sums, row)]
                print(f"{run['speed']:9}{s['scenario']:20}{row[0]:>4}/{len(want)}{row[1]:>7}{row[2]:>9}{row[3]:>7}{pct(own, .5):>17.0f}{s.get('reads', ''):>10}")
            print(f"{run['speed']:9}{'TOTAL':20}{sums[0]:>6}{sums[1]:>7}{sums[2]:>9}{sums[3]:>7}{pct(delays, .5):>17.0f}   cpu {run['cpuPercentPerWatcher']}% of a core")


if __name__ == "__main__": (ocr if sys.argv[1] == "ocr" else auto)(sys.argv[2:])
