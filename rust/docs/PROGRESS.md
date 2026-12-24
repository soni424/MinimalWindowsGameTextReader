# Rust rewrite: progress

Working branch: `feat/rust-rewrite`. The C# app in `csharp/` is the reference and the fallback; do not edit it, and do
not install over `D:\Program Files\Game Text Reader` until the owner says so. The C# files that show as modified in
`git status` were changed before this work started and are not part of it.

## Stages

- [x] 1. Audit and baseline (numbers below)
- [ ] 2. Architecture choice, with prototypes (`ARCHITECTURE.md`)
- [ ] 3. Core logic with parity tests
- [ ] 4. Windows layer: capture, OCR, speech, shortcuts, tray
- [ ] 5. Interface, checked visually
- [ ] 6. OCR and Auto-Read improvements, measured
- [ ] 7. Performance tuning and long-run test
- [ ] 8. Bug hunt, full tests
- [ ] 9. Package, migration, final report

## Baseline: C# 2.0.0-dev, build 20261215T090407Z

i5-13420H, RTX 5050 Laptop, 32 GB, Windows 11 26300, 2560x1600@60 + 1920x1080@165 (125%).

| What | Value |
|---|---|
| Installed size | 733 files, 206 MB (ZIP 81 MB) |
| Start to drawn window | 1.79 s median, 5.2 s first run |
| Memory after start | 403 MB working set, 308 MB private, 43 threads |
| Memory in daily use (Preview opened) | 7 processes, 647 MB working set, 768 MB private, 203 threads |
| Idle CPU | 0.8 - 1.35 % of one core (a 20 ms speech timer never stops) |
| Capture 917x155 / 1366x248 / 1900x1000 | 5.5 / 10.1 / 24.4 ms median |
| OCR Standard | 20.7 ms median, 51 ms p95; 6.5 % character errors, 13.0 % word errors, 67.5 % exact |
| OCR Enhanced | 27.2 ms median, 277 ms p95; 6.3 % character errors, 13.0 % word errors, 67.5 % exact |
| Worst OCR groups | text over bright scenery 47.5 %, busy scenery 37 - 41 % character errors |
| Dictionary load | 1.54 s |
| First / later Markdown preview | 2.9 s / 13 ms |
| Speech start, short line (muted) | Zira 45 ms, David 57 ms, Aria 120 ms, Ava HD 135 ms; first use 277 - 769 ms |
| Auto-Read Normal | 11 of 19 lines read, 1746 ms median delay, 6.8 % of a core |
| Auto-Read Fast | 18 of 19, 585 ms, 8.1 % |
| Auto-Read Instant | 19 of 19 plus 3 partial reads, 211 ms, 16.6 % |

Reproduce with `bench/` (`make_dataset.py`, `csharp-baseline`, `score.py`, `startup.ps1`, `measure.ps1`).

## Problems found in the C# app

1. A new `config.before-csharp.N.json` backup is written on every launch (46 so far on the owner's PC).
2. The speech thread polls every 20 ms forever, even when nothing is playing.
3. Every OCR pass encodes the picture as PNG and decodes it again.
4. Normal Auto-Read never settles over a moving background, so it reads nothing.
5. Normal Auto-Read ignores a line that is shown again after a short gap.
6. Preview needs six WebView2 processes and has gone blank twice for two different reasons.
7. No single-instance check; a second copy silently loses its shortcuts.
8. A snippet is captured after the overlay closes, so a line that changes meanwhile is read wrongly.
9. Settings changes to Voice speed/volume rewrite the settings file on every slider step.
