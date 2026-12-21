"""Build positive fixtures for Kodak compression 65000 full-colour routes."""

import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def differential(samples):
    count = (len(samples) + 3) & ~3
    samples += [0] * (count - len(samples))
    sizes = [abs(sample).bit_length() for sample in samples]
    prefix = bytes(a | (b << 4) for a, b in zip(sizes[::2], sizes[1::2]))
    value = offset = 0
    for sample, size in zip(samples, sizes):
        coded = sample if sample >= 0 else (1 << size) - 1 + sample
        value |= coded << offset
        offset += size
    data = bytearray(prefix)
    if count % 8 == 4:
        data.extend(struct.pack(">H", value & 0xffff))
        value >>= 16
        offset -= 16
    while offset > 0:
        a, b, c, d = (value & 0xffffffff).to_bytes(4, "big")
        data.extend((c, d, a, b))
        value >>= 32
        offset -= 32
    return bytes(data)


def color_file(photometric, order, absolute=False):
    width, height = 260, 26
    stream = bytearray()
    ycbcr = photometric == 6
    block_width = 128 if ycbcr else 256
    for y in range(0, height, 2 if ycbcr else 1):
        for x in range(0, width, block_width):
            length = min(block_width, width - x)
            if absolute:
                for _ in range(0, 3 * length, 8):
                    stream.extend(struct.pack(order + "6H", 0xdddd, 0xe123, 0xaf00,
                                              0xb023, 0x8b00, 0x7067))
            elif ycbcr:
                samples = [300 + y, 2, 350 - y, -2, -29, 21]
                for i in range(1, length // 2):
                    samples.extend([i % 3 - 1, -1, 0, 1, 1, -1])
                stream.extend(differential(samples))
            else:
                samples = [480 + y, 520 + y, 560 + y]
                for i in range(1, length):
                    samples.extend([i % 4 - 2, 1 - i % 3, i % 2])
                stream.extend(differential(samples))
    fields = [
        (254, 4, 1, 0), (256, 4, 1, width), (257, 4, 1, height),
        (258, 3, 3, "bits"), (259, 4, 1, 65000), (262, 3, 1, photometric),
        (271, 2, 6, "make"), (272, 2, 11, "model"), (273, 4, 1, "stream"),
        (277, 3, 1, 3), (278, 4, 1, height), (279, 4, 1, len(stream)),
    ]
    chunks = {
        "bits": struct.pack(order + "3H", 14, 14, 14),
        "make": b"Kodak\0",
        "model": b"Color Test\0",
        "stream": stream,
    }
    return tiff(fields, chunks, order)[0]


if __name__ == "__main__":
    write_fixtures(WORK / "part12-kodak-color", [
        ("kodak-rgb-differential.dcr", color_file(2, "<")),
        ("kodak-rgb-absolute.dcr", color_file(2, ">", absolute=True)),
        ("kodak-ycbcr.dcr", color_file(6, "<")),
    ])
    write_fixtures(WORK / "part16-kodak-color", [
        (name, bytes((73 * x + 91) & 255 for x in range(size)))
        for name, size in (
            ("c330-color.raw", 2_247_168),
            ("c330-color-padded.raw", 3_370_752),
            ("c603-color.raw", 460_800),
        )
    ])
