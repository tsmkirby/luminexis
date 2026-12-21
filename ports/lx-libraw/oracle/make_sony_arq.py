"""Generate two small Sony ARQ sensor fixtures with distinguishable channels."""

import argparse
from pathlib import Path
import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import write_fixtures


def arq(order):
    width, height = 96, 64
    pixels = b"".join(
        struct.pack(order + "4H", *(64 * row + col + 257 * channel for channel in range(4)))
        for row in range(height) for col in range(width)
    )
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 4, "bits"), (259, 3, 1, 1), (262, 3, 1, 32892),
        (271, 2, 5, "make"), (272, 2, 10, "model"), (273, 4, 1, "raster"),
        (277, 3, 1, 4), (278, 4, 1, height), (279, 4, 1, len(pixels)), (284, 3, 1, 1),
    ]
    data, _ = tiff(fields, {
        "bits": struct.pack(order + "4H", *([16] * 4)),
        "make": b"SONY\0", "model": b"ILCE-7RM3\0", "raster": pixels,
    }, order)
    return data


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    write_fixtures(parser.parse_args().output, [
        ("sony-arq-le.arq", arq("<")),
        ("sony-arq-be.arq", arq(">")),
    ])
