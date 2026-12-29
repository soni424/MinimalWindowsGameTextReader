# Game Text Reader

Reads the dialogue of your games aloud. Draw a box around the place where text appears, press a shortcut, and hear it,
or let Auto-Read speak every new line by itself. Everything happens on your computer, with the text recognition and the
voices of Windows 10 and 11.

[Download the latest Windows release](https://github.com/soni424/MinimalWindowsGameTextReader/releases/latest)

![The reader with formatted text](rust/docs/screenshots/reader-preview.png)

How to start, the shortcuts, settings and building it yourself: [rust/README.md](rust/README.md).

## Repository layout

- `rust/app`, `rust/core`: the program and its tests.
- `rust/bench`: measurements and checks on the real desktop.
- `rust/docs`: [architecture](rust/docs/ARCHITECTURE.md), [features and their tests](rust/docs/PARITY.md),
  [comparison with version 2](rust/docs/BENCHMARKS.md).

## Earlier versions

Version 2 (C#) and version 1 (Python) are no longer in this folder. The source of version 2 is in the Git history at
[v3.0.0](https://github.com/soni424/MinimalWindowsGameTextReader/tree/v3.0.0/csharp), that of version 1 at
[v1.1.1](https://github.com/soni424/MinimalWindowsGameTextReader/tree/v1.1.1).
