"""P8-34: decode a PNG's pixels without a library, then compare two files.

Handles every PNG row filter, both depths. Used to prove our files carry the
same pixels as darktable's even though the filter choice differs (darktable
filters adaptively, we always use Sub).
"""

import struct
import sys
import zlib
from pathlib import Path


def decode(path):
    data = Path(path).read_bytes()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", path
    pos, idat, width, height, depth, color = 8, bytearray(), 0, 0, 0, 0
    while pos < len(data):
        length = struct.unpack(">I", data[pos:pos + 4])[0]
        kind = data[pos + 4:pos + 8]
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color = struct.unpack(">IIBB", body[:10])
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    assert color == 2, f"expected RGB, got colour type {color}"
    raw = zlib.decompress(bytes(idat))
    bpp = 3 * (depth // 8)
    stride = width * bpp
    out = bytearray()
    previous = bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        kind = raw[start]
        row = bytearray(raw[start + 1:start + 1 + stride])
        if kind == 1:  # Sub
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif kind == 2:  # Up
            for i in range(stride):
                row[i] = (row[i] + previous[i]) & 0xFF
        elif kind == 3:  # Average
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + previous[i]) >> 1)) & 0xFF
        elif kind == 4:  # Paeth
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = previous[i]
                c = previous[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                row[i] = (row[i] + pred) & 0xFF
        elif kind != 0:
            raise AssertionError(f"filter {kind} on row {y}")
        out += row
        previous = row
    return width, height, depth, bytes(out)


a_path, b_path = sys.argv[1:3]
aw, ah, ad, a = decode(a_path)
bw, bh, bd, b = decode(b_path)
assert (aw, ah, ad) == (bw, bh, bd), ((aw, ah, ad), (bw, bh, bd))
assert len(a) == len(b), (len(a), len(b))
if ad == 16:
    # Samples are big-endian pairs; a byte-wise comparison would overstate a
    # one-code-value difference in the high byte by a factor of 256.
    a_samples = [struct.unpack(">H", a[i:i + 2])[0] for i in range(0, len(a), 2)]
    b_samples = [struct.unpack(">H", b[i:i + 2])[0] for i in range(0, len(b), 2)]
else:
    a_samples, b_samples = list(a), list(b)
differing = sum(1 for x, y in zip(a_samples, b_samples) if x != y)
worst = 0
sign = 0
for x, y in zip(a_samples, b_samples):
    if x != y:
        worst = max(worst, abs(x - y))
        if x < y:
            sign += 1
print(f"{Path(a_path).name} vs {Path(b_path).name}: {aw}x{ah} at {ad} bit, "
      f"{differing} of {len(a_samples)} samples differ, max delta {worst}, "
      f"ours lower in {sign}")
