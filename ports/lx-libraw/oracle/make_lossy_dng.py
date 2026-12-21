"""Generate JPEG LinearRaw strips and edge tiles for the LibRaw gate."""

import struct
import subprocess

from compare_corpus import UCRT
from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def fixture(order, tiled, opcodes):
    width, height = 117, 65
    tw, th = (48, 40) if tiled else (width, height)
    blocks = []
    for top in range(0, height, th):
        for left in range(0, width, tw):
            pixels = bytes((x * 17 + y * 11 + channel * 47) % 256
                           for y in range(top, top + th) for x in range(left, left + tw)
                           for channel in range(3))
            ppm = f"P6\n{tw} {th}\n255\n".encode("ascii") + pixels
            blocks.append(subprocess.run(
                [str(UCRT / "cjpeg.exe"), "-quality", "83", "-sample", "2x2" if tiled else "1x1"],
                input=ppm, capture_output=True, timeout=600, check=True).stdout)
    count = len(blocks)
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height), (258, 3, 1, 8),
        (259, 3, 1, 34892), (262, 3, 1, 34892), (271, 2, 8, "make"),
        (272, 2, 10, "model"), (277, 3, 1, 3), (284, 3, 1, 1),
        (50706, 1, 4, b"\x01\x04\0\0"),
    ]
    chunks = {"make": b"Fixture\0", "model": b"Lossy DNG\0",
              **{f"block{i}": block for i, block in enumerate(blocks)}}
    if opcodes:
        operations = [struct.pack(">4I4s", 9, 0x01030000, 1, 4, bytes(4))]
        for channel in range(3):
            coefficients = [channel * 0.0625, 0.25, 0.5]
            payload = struct.pack(">9I3d", 0, 0, height, width, channel, 1, 1, 1, 2, *coefficients)
            operations.append(struct.pack(">4I", 8, 0x01030000, 0, len(payload)) + payload)
        chunks["opcodes"] = struct.pack(">I", len(operations)) + b"".join(operations)
        fields.append((51009, 7, len(chunks["opcodes"]), "opcodes"))
    if tiled:
        chunks.update(offsets=bytes(4 * count),
                      counts=struct.pack(order + f"{count}I", *(len(block) for block in blocks)))
        fields.extend([(322, 4, 1, tw), (323, 4, 1, th),
                       (324, 4, count, "offsets"), (325, 4, count, "counts")])
        _, offsets = tiff(sorted(fields), chunks, order)
        chunks["offsets"] = struct.pack(order + f"{count}I", *(offsets[f"block{i}"] for i in range(count)))
    else:
        fields.extend([(273, 4, 1, "block0"), (278, 4, 1, th), (279, 4, 1, len(blocks[0]))])
    return tiff(sorted(fields), chunks, order)[0]


if __name__ == "__main__":
    write_fixtures(WORK / "part15-lossy-dng", [
        ("lossy-rgb-le-strip.dng", fixture("<", False, False)),
        ("lossy-rgb-be-tiles.dng", fixture(">", True, False)),
        ("lossy-rgb-le-polynomial.dng", fixture("<", True, True)),
    ])
