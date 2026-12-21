"""Generate sensor fixtures for Kodak compression 262 and uncompressed DC120."""

import struct
import subprocess

from compare_corpus import UCRT
from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def compression_262():
    width, height = 97, 69
    codes = [
        ["00", "010", "011", "100", "101", "110", "1110", "11110", "111110", "111111"],
        ["00", "01", "10", "110", "1110", "11110", "111110", "1111110",
         "11111110", "11111111"],
    ]
    strips = []
    for row_start in range(0, height, 32):
        raw = []
        bits = []
        for y in range(min(32, height - row_start)):
            for x in range(width):
                chess = (x + y) & 1
                i = len(raw)
                a, b = (i - 2, i - 2 * width) if chess else (i - width - 1, i - width + 1)
                neighbors = [raw[j] for j in (a if x > chess else -1, b) if j >= 0]
                prediction = sum(neighbors) // len(neighbors) if neighbors else (raw[i - 2] if x > 1 else 0)
                sample = (x * 7 + (y + row_start) * 11) % 256
                delta = sample - prediction
                size = abs(delta).bit_length()
                bits.append(codes[chess][size])
                if size:
                    residual = delta if delta >= 0 else (1 << size) - 1 + delta
                    bits.append(f"{residual:0{size}b}")
                raw.append(sample)
        packed = "".join(bits)
        packed = packed.ljust((len(packed) + 7) // 8 * 8, "0")
        strips.append(int(packed, 2).to_bytes(len(packed) // 8, "big") + bytes(7))

    # The table lives at TIFF StripOffsets. Its entries are big-endian even with
    # a little-endian TIFF header, and the third strip is physically first.
    payload = strips[2] + strips[0] + strips[1]
    make, model = b"Kodak\0", b"Differential Test\0"
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 1, 8), (259, 4, 1, 262), (262, 3, 1, 32803),
        (271, 2, len(make), "make"), (272, 2, len(model), "model"),
        (273, 4, 1, "table"), (277, 3, 1, 1), (278, 4, 1, 32),
        (279, 4, 1, len(payload)), (33422, 1, 4, b"\0\1\1\2"),
        (50712, 3, 256, "curve"),
    ]
    chunks = {
        "make": make, "model": model, "table": bytes(16), "payload": payload,
        "curve": struct.pack("<256H", *(n * 4 + n % 3 for n in range(256))),
    }
    out, offsets = tiff(fields, chunks, "<")
    base = offsets["payload"]
    struct.pack_into(">4I", out, offsets["table"], base + len(strips[2]),
                     base + len(strips[2]) + len(strips[0]), base, 0)
    return out


def dc120(sampling=None):
    width, height = 848, 976
    if sampling is None:
        data = bytes((x * 17 + y * 11 + x // 256) % 256
                     for y in range(height) for x in range(width))
    else:
        rgb = bytes(sample & 255 for y in range(height // 2) for x in range(width)
                    for sample in (x * 7 + y * 13, x * 17 + y * 11, x * 19 + y * 3))
        ppm = f"P6\n{width} {height // 2}\n255\n".encode("ascii") + rgb
        jpeg = subprocess.run([str(UCRT / "cjpeg.exe"), "-quality", "83", "-sample", sampling],
                              input=ppm, capture_output=True, timeout=600, check=True).stdout
        data = bytearray(jpeg)
        end = len(data) & ~1
        data[:end:2], data[1:end:2] = data[1:end:2], data[:end:2]
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 1, 8), (259, 4, 1, 1 if sampling is None else 7), (262, 3, 1, 32803),
        (271, 2, 6, "make"), (272, 2, 6, "model"), (273, 4, 1, "data"),
        (277, 3, 1, 1), (278, 4, 1, height), (279, 4, 1, len(data)),
        (33422, 1, 4, b"\0\1\1\2"),
    ]
    return tiff(fields, {"make": b"Kodak\0", "model": b"DC120\0", "data": data}, "<")[0]


if __name__ == "__main__":
    write_fixtures(WORK / "part13-kodak", [
        ("kodak-differential.dcr", compression_262()), ("kodak-dc120.kdc", dc120()),
    ])
    write_fixtures(WORK / "part14-dc120-jpeg", [
        ("kodak-dc120-444.kdc", dc120("1x1,1x1,1x1")),
        ("kodak-dc120-420.kdc", dc120("2x2,1x1,1x1")),
    ])
