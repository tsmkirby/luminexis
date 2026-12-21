"""Generate RW2 CameraIFDs with independent endianness and populated maker fields."""

import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def capture(camera_order, direct_multishot, l_mount=False):
    order = "<"
    camera_fields = [
        (0x1001, 4, 1, 2), (0x1100, 3, 1, 0xFFF5), (0x1101, 3, 1, 77),
        (0x1105, 4, 1, 901),
        (0x1201, 258, 4, 257) if l_mount else (0x1201, 3, 1, b"\x06\x17\0\0"),
        (0x1202, 3, 1, 0x0123 if l_mount else b"\x12\x34\0\0"),
        (0x2009, 3, 8, "black"),
    ]
    black = struct.pack(camera_order + "8H", 101, 103, 105, 107, 201, 203, 205, 207)
    camera, _ = tiff(camera_fields, {"black": black}, camera_order)
    width, height = 140, 96
    payload = bytes(width * 8 // 7 * height + 16384)
    fields = [
        (1, 7, 4, b"0100"), (2, 3, 1, width), (3, 3, 1, height),
        (4, 3, 1, 0), (5, 3, 1, 0), (6, 3, 1, height), (7, 3, 1, width),
        (9, 3, 1, 1), (10, 3, 1, 12), (11, 3, 1, 34316),
        (24, 3, 1, 11), (25, 3, 1, 17), (26, 3, 1, 23), (45, 3, 1, 4),
        (271, 2, 10, "make"), (272, 2, 8, "model"), (279, 4, 1, len(payload)),
        (280, 4, 1, "raw"), (284, 3, 1, 385), (288, 7, len(camera), "camera"),
    ]
    if direct_multishot:
        fields.append((289, 4, 1, 65536))
    data, _ = tiff(fields, {"make": b"Panasonic\0", "model": b"Fixture\0",
                            "camera": camera, "raw": payload}, order)
    struct.pack_into("<H", data, 2, 0x55)
    return data


if __name__ == "__main__":
    write_fixtures(WORK / "part15-panasonic-metadata", [
        ("panasonic-camera-ifd-be.rw2", capture(">", False)),
        ("panasonic-camera-ifd-le.rw2", capture("<", True)),
        ("panasonic-camera-ifd-l-mount.rw2", capture("<", True, True)),
    ])
