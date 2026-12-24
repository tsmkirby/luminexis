"""P8-34: compare the TIFF strip layout of darktable's and our compressed files."""

import struct
import sys
from pathlib import Path


def ifd(path):
    data = Path(path).read_bytes()
    endian = data[:2]
    assert endian in (b"II", b"MM"), endian
    order = "<" if endian == b"II" else ">"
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
    return {
        "compression": values(259, 2)[0],
        "predictor": values(317, 2)[0] if 317 in tags else 0,
        "rows_per_strip": values(278, 4)[0] if 278 in tags else None,
        "strip_offsets": values(273, 4),
        "strip_byte_counts": values(279, 4),
        "width": values(256, 4)[0] if 256 in tags else None,
        "height": values(257, 4)[0] if 257 in tags else None,
    }


for path in sys.argv[1:]:
    info = ifd(path)
    counts = info["strip_byte_counts"]
    size = Path(path).stat().st_size
    print(f"{Path(path).name}: {size} bytes, {info['width']}x{info['height']}, "
          f"compression {info['compression']}, predictor {info['predictor']}, "
          f"rows/strip {info['rows_per_strip']}, {len(counts)} strips, "
          f"first strips {counts[:6]}")
