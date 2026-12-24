"""P8-34: do darktable's and our 16-bit TIFF pixels differ, and by how much?

Decodes both files with the `tiff` semantics through Pillow-free code: the strips
are zlib streams, so this inflates them and compares sample by sample.
"""

import struct
import sys
import zlib
from pathlib import Path


def read(path):
    data = Path(path).read_bytes()
    order = "<" if data[:2] == b"II" else ">"
    offset = struct.unpack(order + "I", data[4:8])[0]
    count = struct.unpack(order + "H", data[offset:offset + 2])[0]
    tags = {}
    for i in range(count):
        entry = data[offset + 2 + i * 12: offset + 14 + i * 12]
        tag, kind, n = struct.unpack(order + "HHI", entry[:8])
        tags[tag] = (kind, n, entry[8:12])

    def values(tag, size):
        kind, n, raw = tags[tag]
        if n * size <= 4:
            return struct.unpack(order + (("H" if size == 2 else "I") * n), raw[:n * size])
        ptr = struct.unpack(order + "I", raw)[0]
        return struct.unpack(order + (("H" if size == 2 else "I") * n), data[ptr:ptr + n * size])

    width = values(256, 4)[0]
    height = values(257, 4)[0]
    offsets = values(273, 4)
    counts = values(279, 4)
    samples = []
    for start, size in zip(offsets, counts):
        samples.append(zlib.decompress(data[start:start + size]))
    return width, height, samples


a_path, b_path = sys.argv[1:3]
aw, ah, a = read(a_path)
bw, bh, b = read(b_path)
assert (aw, ah) == (bw, bh), ((aw, ah), (bw, bh))
# One file may put several rows in a strip and the other one; flatten first.
# The 8-bit files carry three bytes per pixel, the 16-bit ones six.
if len(a[0]) % aw or len(a[0]) // aw not in (3, 6):
    raise SystemExit(f"unexpected row length {len(a[0])} for width {aw}")
sample_bytes = 1 if len(a[0]) // aw == 3 else 2
row_bytes = aw * 3 * sample_bytes
a_rows = [row for strip in a for row in (strip[i:i + row_bytes] for i in range(0, len(strip), row_bytes))]
b_rows = [row for strip in b for row in (strip[i:i + row_bytes] for i in range(0, len(strip), row_bytes))]
assert len(a_rows) == len(b_rows), (len(a_rows), len(b_rows))
differing = 0
max_delta = 0
total = 0
sign = 0
for row_a, row_b in zip(a_rows, b_rows):
    for i in range(0, len(row_a), sample_bytes):
        sa = int.from_bytes(row_a[i:i + sample_bytes], "little")
        sb = int.from_bytes(row_b[i:i + sample_bytes], "little")
        total += 1
        if sa != sb:
            differing += 1
            max_delta = max(max_delta, abs(sa - sb))
            if sa < sb:
                sign += 1
print(f"{total} samples of {sample_bytes * 8} bit, {differing} differ, "
      f"max delta {max_delta}, ours lower in {sign} of them")
