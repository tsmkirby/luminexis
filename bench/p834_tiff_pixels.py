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
differing = 0
max_delta = 0
total = 0
sign = 0
for row_a, row_b in zip(a, b):
    assert len(row_a) == len(row_b), (len(row_a), len(row_b))
    for i in range(0, len(row_a), 2):
        sa = struct.unpack("<H", row_a[i:i + 2])[0]
        sb = struct.unpack("<H", row_b[i:i + 2])[0]
        total += 1
        if sa != sb:
            differing += 1
            max_delta = max(max_delta, abs(sa - sb))
            if sa < sb:
                sign += 1
print(f"{total} samples, {differing} differ, max delta {max_delta}, "
      f"ours lower in {sign} of them")
