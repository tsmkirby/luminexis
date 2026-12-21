"""Build endian, strip, tile, and EXIF/GPS fixtures for the LibRaw probes."""

import struct
import zlib

from make_legacy_layouts import WORK, tiff
from make_vintage_layouts import write_fixtures


def fixture(order, bits, channels, tiled, exif_space, interop, predictor=0, white=0, tile_width=64):
    width, height = 146, 134
    # Four tile offsets trigger LibRaw's Sinar four-shot identification branch.
    block_width, block_height = (tile_width, 80) if tiled else (width, 64)
    bytes_per_sample = bits // 8
    shift = {16: 10, 24: 16, 32: 23}[bits]
    bias = {16: 15, 24: 63, 32: 127}[bits]
    endian = "little" if order == "<" and not predictor else "big"
    patterns = [0, 1 << (bits - 1), 1, (1 << shift) - 1, bias << shift,
                ((bias + 2) << shift) + 45, (1 << (bits - 1)) + (bias << shift)]
    if bits != 32:
        patterns += [(2 * bias + 1) << shift, ((2 * bias + 1) << shift) + 1]
    blocks = []
    for top in range(0, height, block_height):
        for left in range(0, width, block_width):
            rows = block_height if tiled else min(block_height, height - top)
            block = bytearray()
            for row in range(rows):
                for col in range(block_width):
                    for c in range(channels):
                        index = (top + 2 * row + left + 3 * col + c) % len(patterns)
                        value = patterns[index]
                        if top + row < height and left + col >= width:
                            value = ((2 * bias) << shift) + 79
                        block.extend(value.to_bytes(bytes_per_sample, endian))
            if predictor:
                words = block_width * channels
                row_bytes = words * bytes_per_sample
                factor = {3: 1, 34894: 2, 34895: 4}[predictor]
                distance = channels * factor
                predicted = (block_width // factor) * distance * bytes_per_sample
                delta = bytearray()
                for row_start in range(0, len(block), row_bytes):
                    row = block[row_start:row_start + row_bytes]
                    planar = b"".join(row[i::bytes_per_sample] for i in range(bytes_per_sample))
                    delta.extend(planar[:distance])
                    delta.extend((planar[i] - planar[i - distance]) % 256
                                 for i in range(distance, predicted))
                    delta.extend(planar[max(distance, predicted):])
                block = zlib.compress(delta)
            blocks.append(block)
    count = len(blocks)
    chunks = {
        "make": b"Fixture\0",
        "model": b"Float DNG\0",
        "offsets": bytes(4 * count),
        "counts": struct.pack(order + f"{count}I", *(len(block) for block in blocks)),
        "exif": bytes(30),
        "interop": bytes(18),
        "gps": bytes(2 + 12 * 8 + 4),
        "latitude": struct.pack(order + "6I", 48, 1, 12, 1, 293, 10),
        "longitude": struct.pack(order + "6I", 29, 1, 6, 1, 157, 11),
        "timestamp": struct.pack(order + "6I", 12, 1, 34, 1, 101, 3),
        "altitude": struct.pack(order + "2I", 87, 2),
        **{f"block{index}": block for index, block in enumerate(blocks)},
    }
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 1, bits), (259, 3, 1, 8 if predictor else 1), (262, 3, 1, 32803 if channels == 1 else 34892),
        (271, 2, 8, "make"), (272, 2, 10, "model"), (277, 3, 1, channels),
        (284, 3, 1, 1), (339, 3, 1, 3),
        (34665, 4, 1, "exif"), (34853, 4, 1, "gps"), (50706, 1, 4, b"\x01\x04\0\0"),
    ]
    if predictor:
        fields.append((317, 3, 1, predictor))
    if white:
        fields.append((50717, 4, 1, white))
    if channels == 1:
        fields.extend([(33421, 3, 2, struct.pack(order + "HH", 2, 2)), (33422, 1, 4, b"\0\1\1\2")])
    if tiled:
        fields.extend([(322, 4, 1, block_width), (323, 4, 1, block_height),
                       (324, 4, count, "offsets"), (325, 4, count, "counts")])
    else:
        fields.extend([(273, 4, count, "offsets"), (278, 4, 1, block_height), (279, 4, count, "counts")])
    fields.sort()
    _, offsets = tiff(fields, chunks, order)

    def directory(entries):
        body = bytearray(struct.pack(order + "H", len(entries)))
        for tag, kind, count, value in entries:
            body.extend(struct.pack(order + "HHI", tag, kind, count))
            body.extend(value if isinstance(value, bytes) else struct.pack(order + "I", offsets[value]))
        return body + bytes(4)

    chunks["offsets"] = struct.pack(order + f"{count}I", *(offsets[f"block{i}"] for i in range(count)))
    chunks["exif"] = directory([(0xa001, 3, 1, struct.pack(order + "HH", exif_space, 0)),
                                (0xa005, 4, 1, "interop")])
    chunks["interop"] = directory([(1, 2, 4, interop)])
    chunks["gps"] = directory([(1, 2, 2, b"N\0\0\0"), (2, 5, 3, "latitude"),
                               (3, 2, 2, b"W\0\0\0"), (4, 5, 3, "longitude"),
                               (5, 1, 1, b"\1\0\0\0"), (6, 5, 1, "altitude"),
                               (7, 5, 3, "timestamp"), (9, 2, 2, b"A\0\0\0")])
    return tiff(fields, chunks, order)[0]


if __name__ == "__main__":
    write_fixtures(WORK / "part10-float-dng", [
        ("float16-cfa-le-strips.dng", fixture("<", 16, 1, False, 1, b"R98\0")),
        ("float24-cfa-le-tiles.dng", fixture("<", 24, 1, True, 65535, b"R03\0")),
        ("float24-cfa-be-strips.dng", fixture(">", 24, 1, False, 65535, b"R98\0")),
        ("float32-rgb-be-tiles.dng", fixture(">", 32, 3, True, 2, b"R98\0")),
        ("float16-rgbg-be-tiles.dng", fixture(">", 16, 4, True, 65535, b"\0" * 4)),
        ("float32-cfa-le-strips.dng", fixture("<", 32, 1, False, 1, b"R03\0")),
    ])
    write_fixtures(WORK / "part15-deflate-dng", [
        ("float16-cfa-le-strips.dng", fixture("<", 16, 1, False, 1, b"R98\0", 3)),
        ("float24-rgb-be-tiles.dng", fixture(">", 24, 3, True, 1, b"R98\0", 34894)),
        ("float32-rgbg-le-tiles.dng", fixture("<", 32, 4, True, 1, b"R98\0", 34895, 8000)),
        ("float24-cfa-be-odd-tiles.dng", fixture(">", 24, 1, True, 1, b"R98\0", 34894, tile_width=47)),
    ])
