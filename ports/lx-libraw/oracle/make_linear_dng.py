"""Generate packed unsigned LinearRaw DNG strip and edge tile cases."""

import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def linear(order, bits, channels, tiled):
    width, height = 117, 65
    tw, th = (47, 38) if tiled else (width, height)
    blocks = []
    for top in range(0, height, th):
        for left in range(0, width, tw):
            rows = []
            for y in range(th):
                samples = [(13 * (top + y) + 17 * (left + x) + 89 * c) % 787
                           for x in range(tw) for c in range(channels)]
                if bits == 16:
                    rows.append(struct.pack(order + f"{len(samples)}H", *samples))
                else:
                    stream = "".join(f"{n:0{bits}b}" for n in samples)
                    stream = stream.ljust((len(stream) + 7) // 8 * 8, "0")
                    rows.append(int(stream, 2).to_bytes(len(stream) // 8, "big"))
            blocks.append(b"".join(rows))
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 1, bits), (259, 3, 1, 1), (262, 3, 1, 34892),
        (271, 2, 8, "make"), (272, 2, 11, "model"), (277, 3, 1, channels),
        (284, 3, 1, 1), (339, 3, 1, 1), (50706, 1, 4, b"\x01\x04\0\0"),
        (50712, 3, 769, "curve"),
    ]
    count = len(blocks)
    chunks = {"make": b"Fixture\0", "model": b"Linear DNG\0",
              "curve": struct.pack(order + "769H", *(7 + 3 * n for n in range(769))),
              **{f"block{i}": block for i, block in enumerate(blocks)}}
    if tiled:
        chunks.update(offsets=bytes(4 * count), counts=struct.pack(order + f"{count}I", *(len(block) for block in blocks)))
        fields.extend([(322, 4, 1, tw), (323, 4, 1, th),
                       (324, 4, count, "offsets"), (325, 4, count, "counts")])
        _, offsets = tiff(fields, chunks, order)
        chunks["offsets"] = struct.pack(order + f"{count}I", *(offsets[f"block{i}"] for i in range(count)))
    else:
        fields.extend([(273, 4, 1, "block0"), (278, 4, 1, th), (279, 4, 1, len(blocks[0]))])
    return tiff(fields, chunks, order)[0]


if __name__ == "__main__":
    write_fixtures(WORK / "part14-linear-dng", [
        ("linear-rgb16-be-strip.dng", linear(">", 16, 3, False)),
        ("linear-rgb12-le-tiles.dng", linear("<", 12, 3, True)),
        ("linear-rgbg16-le-tiles.dng", linear("<", 16, 4, True)),
    ])
