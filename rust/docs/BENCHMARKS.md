# Version 2 (C#) and version 3 (Rust) compared

Measured on 24 December 2026 on one PC: i5-13420H, 32 GB, Windows 11 (26300), 1920 x 1080 at 165 Hz and 125 %.
Version 2 is build `20261215T090407Z`, version 3 the release build of this branch. The PC was in normal use, so single
values vary; compare the size of the differences, not the last digit.

## Size, start and memory

| | Version 2 | Version 3 |
|---|---|---|
| Program folder | 733 files, 206 MB | 4 files, 7.3 MB |
| ZIP | 81 MB | 3.4 MB |
| Start to finished window, median (worst) of 5 / 7 | 963 ms (998) | 117 ms (178) |
| Memory at rest, simple voice: working set / private | 369 / 267 MB, 45 threads | 72 / 31 MB, 20 threads |
| The same with the voice Ava HD | 389 / 282 MB | 148 / 91 MB (voice already loaded) |
| Memory during Auto-Read, window closed | 467 - 496 / 325 - 350 MB | 71 / 24 MB |
| Processor at rest | 0.2 % of one core | 0 - 0.2 % |

An earlier measurement of version 2 on a busier PC gave 1.79 s for the start and, with its preview open, 7 processes and
768 MB of private memory. Starts after a reboot were not measured.

## Recognising text

Pictures of game dialogue made for this purpose: 18 styles, from plain boxes to text over bright scenery. The first set
was used while improving recognition. The second has other sentences, fonts and scenes and was only used for this table.

| Second set, 108 pictures | V2 Standard | V2 Enhanced | V3 Standard | V3 Enhanced |
|---|---|---|---|---|
| Wrong letters | 5.5 % | 5.6 % | 4.4 % | **0.9 %** |
| Wrong words | 9.3 % | 9.2 % | 7.8 % | **2.6 %** |
| Pictures without any mistake | 66.7 % | 66.7 % | 66.7 % | **79.6 %** |
| Text over bright scenery, wrong letters | 54.9 % | 55.1 % | 45.8 % | **9.9 %** |
| Time, median / 95th percentile | 17 / 24 ms | 19 / 169 ms | 4 / 8 ms | 5 / 35 ms |

| First set, 144 pictures | V2 Standard | V2 Enhanced | V3 Standard | V3 Enhanced |
|---|---|---|---|---|
| Wrong letters | 6.0 % | 5.8 % | 5.8 % | **1.0 %** |
| Wrong words | 11.2 % | 11.2 % | 10.3 % | **2.4 %** |
| Pictures without any mistake | 68.1 % | 68.1 % | 69.4 % | **82.6 %** |

These are made-up pictures. Real games will give other numbers; the comparison between the versions is what counts.

## Auto-Read on the real desktop

A stand-in game types five lines over moving scenery; both programs read it with the voice David and their window
closed. "After the line is complete" is the time until its last words were found.

| | Version 2 | Version 3 |
|---|---|---|
| Normal, after the line is complete, median | 1428 ms | 373 ms |
| Fast | 375 ms | 102 ms |
| Instant, first words after the line begins | 148 ms, in pieces of words | 735 ms, whole phrases |
| Found text to first sound | about 80 ms (69 - 404), the first time 630 - 1570 ms | 5 - 14 ms |
| Processor, share of one core: Normal / Fast / Instant | 31 / 34 / 41 % | 3 / 5 / 7 % |
| of which .NET compiling itself | 24 / 24 / 25 % | - |

The compiling fades after some minutes of use, so 7 / 10 / 16 % is the fairer long-term value for version 2.

In 18 simulated runs over 6 scenes with 19 lines, version 3 read 19 of 19 lines every time. Version 2 read 11 (Normal),
18 (Fast) and 19 plus 3 fragments (Instant). On five recordings of the real stand-in window, replayed from six starting
moments in all three modes, all 450 lines were read with every word right.

## Interface and capture

| | Version 2 | Version 3 |
|---|---|---|
| First formatted preview | 2.9 s | 56 ms |
| Drawing the whole window | not measured | 1 ms; 3.5 ms at 2560 x 1400 |
| Preview of a 1 MB text | not measured | first screen after 80 ms, the rest in steps of 13 ms |
| Capturing a box of 917 x 155 / 1366 x 248 | 5.5 / 10.1 ms | 5.8 / 5.6 ms |
| Capturing 1900 x 1000 | 24 ms | 19 ms |

## Endurance

Ten minutes without pause: 6,700 captures with recognition, speech in nine changing voices, typing, previews and 20,000
drawings. Handles, drawing objects and window objects stayed constant. Private memory moved between 79 and 140 MB
depending on the voice. Recognition, text and preview alone stay within 4 MB over thousands of rounds. Loading a natural
voice again costs about 2 MB each time, which belongs to the voice software and is returned when the voice is unloaded.

## Not measured

- The effect on the frame rate of a real game. No game was available for a repeatable test. The processor use above and
  the absence of any graphics card use are the only evidence.
- HDR screens, exclusive fullscreen, and several screens at once (only one was connected at the end).
- Hours of continuous use.

## Repeating it

```powershell
python bench/make_dataset.py; python bench/make_holdout.py      # the pictures (deletes bench/data first)
cargo build --release --bin gtr-bench
target/release/gtr-bench ocr bench/data out.json                 # also: auto, views, long, leak, soak, voices, pipeline
python bench/score.py ocr bench/results/csharp-ocr.json out.json
python bench/desktop_test.py normal hidden                       # takes the front of the desktop for half a minute
./bench/startup.ps1 -Exe <program> -Runs 5
```
