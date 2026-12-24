"""Packs the SymSpell English frequency lists into the binary files the app embeds.

    python pack_dictionary.py <folder with the two .txt files>

words.bin  u32 count n, n x f32 frequency, (n + 1) x u32 text offset, text (sorted, no separators)
pairs.bin  (n + 1) x u32 first pair of each left word, pairs x u32 right word index, pairs x f32 frequency
Sorted arrays need no loading step: the app searches them in place inside its own file.
"""
import struct, sys
from pathlib import Path

folder, here = Path(sys.argv[1]), Path(__file__).parent
words = {}
for line in open(folder / "frequency_dictionary_en_82_765.txt", encoding="utf-8-sig"):
    word, count = line.rstrip("\r\n").rsplit(" ", 1)
    words[word] = int(count)
names = sorted(words, key=lambda w: w.encode())
index = {w: i for i, w in enumerate(names)}
pairs = []
for line in open(folder / "frequency_bigramdictionary_en_243_342.txt", encoding="utf-8-sig"):
    left, right, count = line.split()
    pairs.append((index[left], index[right], int(count)))
pairs.sort()
offsets, text = [0], b""
for w in names:
    text += w.encode()
    offsets.append(len(text))
n = len(names)
(here / "words.bin").write_bytes(struct.pack("<I", n) + struct.pack(f"<{n}f", *(words[w] for w in names)) + struct.pack(f"<{n + 1}I", *offsets) + text)
starts, k = [], 0
for i in range(n + 1):
    while k < len(pairs) and pairs[k][0] < i: k += 1
    starts.append(k)
(here / "pairs.bin").write_bytes(struct.pack(f"<{n + 1}I", *starts) + struct.pack(f"<{len(pairs)}I", *(p[1] for p in pairs)) + struct.pack(f"<{len(pairs)}f", *(p[2] for p in pairs)))
print(n, "words,", len(pairs), "pairs")
