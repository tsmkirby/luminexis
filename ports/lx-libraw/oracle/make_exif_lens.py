"""Generate small TIFF and EXIF lens-tag fixtures with no source photos."""

import argparse
from pathlib import Path
import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def fixture(order, nested, placeholder):
    width, height = 96, 64
    chunks = {
        "make": b"Fixture\0",
        "model": b"Lens test\0",
        "lens_make": b"Fixture Optics\0",
        "lens_model": b"---- unknown\0" if placeholder else b"Zoom 28-85\0",
        "lens_serial": b"----0000\0" if placeholder else b"1234567\0",
        "lens_spec": struct.pack(order + "8I", 28, 1, 85, 1, 28, 10, 45, 10),
        "dng_spec": struct.pack(order + "8I", 24, 1, 70, 1, 4, 1, 4, 1),
        "aperture": struct.pack(order + "2I", 7, 2),
        "temperature": struct.pack(order + "2i", -41, 4),
        "humidity": struct.pack(order + "2I", 127, 2),
        "pressure": struct.pack(order + "2I", 101325, 1),
        "depth": struct.pack(order + "2i", -3, 2),
        "acceleration": struct.pack(order + "2I", 981, 100),
        "elevation": struct.pack(order + "2i", -359, 8),
        "image_id": b"unique-image-ID\0",
        "raw_id": bytes(range(16)),
        "original_name": b"fixture-original.raw\0",
        "pixels": bytes(width * height * 2),
    }
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 1, 16), (259, 3, 1, 1), (262, 3, 1, 32803),
        (271, 2, len(chunks["make"]), "make"), (272, 2, len(chunks["model"]), "model"),
        (273, 4, 1, "pixels"), (277, 3, 1, 1), (278, 4, 1, height),
        (279, 4, 1, len(chunks["pixels"])), (33421, 3, 2, struct.pack(order + "2H", 2, 2)),
        (33422, 1, 4, b"\0\1\1\2"), (50706, 1, 4, b"\1\4\0\0"),
    ]
    lens = [
        (0x9205, 5, 1, "aperture"), (0xa405, 3, 1, 42),
        (0xa432, 5, 4, "lens_spec"),
        (0xa433, 2, len(chunks["lens_make"]), "lens_make"),
        (0xa434, 2, len(chunks["lens_model"]), "lens_model"),
        (0xa435, 2, len(chunks["lens_serial"]), "lens_serial"),
        (0xc630, 5, 4, "dng_spec"),
        (0x9400, 10, 1, "temperature"), (0x9401, 5, 1, "humidity"),
        (0x9402, 5, 1, "pressure"), (0x9403, 10, 1, "depth"),
        (0x9404, 5, 1, "acceleration"), (0x9405, 10, 1, "elevation"),
        (0xa420, 2, len(chunks["image_id"]), "image_id"),
        (0xc65d, 1, len(chunks["raw_id"]), "raw_id"),
        (0xc68b, 2, len(chunks["original_name"]), "original_name"),
    ]
    if nested:
        fields.append((34665, 4, 1, "exif"))
        chunks["exif"] = bytes(2 + 12 * len(lens) + 4)
        _, offsets = tiff(sorted(fields), chunks, order)
        exif = bytearray(struct.pack(order + "H", len(lens)))
        for code, kind, count, value in lens:
            exif.extend(struct.pack(order + "HHI", code, kind, count))
            exif.extend(struct.pack(order + "HH", value, 0) if kind == 3
                        else struct.pack(order + "I", offsets[value]))
        chunks["exif"] = exif + bytes(4)
    else:
        fields.extend(lens)
    return tiff(sorted(fields), chunks, order)[0]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, nargs="?", default=WORK / "part17-exif-lens")
    write_fixtures(parser.parse_args().output, [
        ("lens-tiff-le.dng", fixture("<", False, False)),
        ("lens-exif-be.dng", fixture(">", True, False)),
        ("lens-placeholder-le.dng", fixture("<", True, True)),
    ])
