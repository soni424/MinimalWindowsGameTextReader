import json, sys
for r in json.load(open(sys.argv[1])): print(f"{r['screen']:14}{r['size']:>11}  capture {r['captureMs']['median']:6} ms (p95 {r['captureMs']['p95']:6})  look {r['lookMs']['median']:5} ms  cpu {r['cpuMsEach']:.2f} ms")
