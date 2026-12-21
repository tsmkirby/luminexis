"""Write compact IIQs that exercise the Phase One output correction records."""

import hashlib
import json
from pathlib import Path
import struct


WIDTH = 65
HEIGHT = 64


def pixels(order):
    raster = bytearray()
    offsets = []
    for row in range(HEIGHT):
        offsets.append(len(raster))
        bits = ""
        for col in range(WIDTH):
            if col < WIDTH // 8 * 8 and col % 8 == 0:
                bits += "000000000000" if col == 0 else "11"
            sample = 1000 + 64 * row + 99 * col
            bits += f"{sample:016b}"
        bits += "0" * (-len(bits) % 32)
        for offset in range(0, len(bits), 32):
            raster.extend(struct.pack(order + "I", int(bits[offset:offset + 32], 2)))
    return raster, struct.pack(order + f"{HEIGHT}I", *offsets)


def make_iiq(order, index):
    pack = lambda fmt, *fields: struct.pack(order + fmt, *fields)
    marker = b"II" if order == "<" else b"MM"
    directory = bytearray(marker * 2 + pack("2I", 0x52617700, 0))
    records = []

    def add(tag, payload):
        records.append((tag, 0, len(payload), len(directory)))
        directory.extend(payload)

    def table(key, gain):
        head = pack("9I", 0, 3, 3, 2, 1, 0, 0, 0, 0)
        values = pack("9f", *[gain + value * 0.0625 for value in range(9)])
        knots = pack("9H", *([0, 8192, 28000] * 3))
        return head + pack("H", key) + values + knots

    correction = bytearray(marker + bytes(6) + pack("I", 12))
    entries = [
        (0x419, pack("I8f", 0, 0, 25, 0, 0, 0, 0, 0.00390625, 20)),
        (0x412, table(100, -0.25)),
        (0x412, table(300, 1.0625)),
    ]
    correction.extend(pack("2I", len(entries), 0))
    offset = len(correction) + 12 * len(entries)
    for tag, payload in entries:
        correction.extend(pack("3I", tag, len(payload), offset))
        offset += len(payload)
    for _, payload in entries:
        correction.extend(payload)

    raster, offsets = pixels(order)
    add(0x10F, raster)
    add(0x110, correction)
    add(0x21C, offsets)
    add(0x301, b"P20 camera\0".ljust(256, b"\0"))
    for tag, value in [
        (0x108, WIDTH), (0x109, HEIGHT), (0x10C, WIDTH), (0x10D, HEIGHT),
        (0x10E, 3), (0x210, struct.unpack(order + "I", pack("f", 22))[0]),
        (0x21A, index), (0x222, WIDTH // 2),
    ]:
        records.append((tag, 4, 4, value))
    directory[8:12] = pack("I", len(directory))
    directory.extend(pack("2I", len(records), 0))
    for record in records:
        directory.extend(pack("4I", *record))
    return directory


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    destination = parser.parse_args().output
    destination.mkdir(parents=True, exist_ok=True)
    manifest = []
    for order, index, name in [
        ("<", 290, "closer-second"),
        (">", 200, "tied-first"),
    ]:
        name += ".IIQ"
        data = make_iiq(order, index)
        (destination / name).write_bytes(data)
        manifest.append({"file": name, "sha256": hashlib.sha256(data).hexdigest()})
    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
