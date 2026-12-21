"""Generate Kodak RADC fixtures with literal, differential and repeat tokens."""

import struct

from make_legacy_layouts import tiff
from make_vintage_layouts import WORK, write_fixtures


def radc(width, height, literal_bits):
    stream = []
    for block in range(height // 4):
        gains = (2, 58, 13) if block & 1 else (61, 3, 29)
        stream.extend(f"{gain:06b}" for gain in gains)
        for band in range(4):
            stream.append("11111111")  # Tree 1 selects literal tree 8.
            for position in range(4):
                literal = (block * 13 + band * 7 + position * 11) % (1 << literal_bits)
                stream.append(f"{literal:0{literal_bits}b}")
            stream.extend(("1110", "1111", "10", "11", "11", "10"))  # Eight repeats, then continue.
            stream.extend(("01", "11"))  # Two more repeats.
            stream.append("0" + "0101")  # Tree 0 selects signed residual tree 11.
            stream.extend("10" + ("1010" if group & 1 else "0011")
                          for group in range(width // 4 - 12))
    bits = "".join(stream)
    bits = bits.ljust((len(bits) + 7) // 8 * 8, "0")
    return int(bits, 2).to_bytes(len(bits) // 8, "big") + bytes(8)


def quicktake(model_200):
    width, height = (96, 64) if model_200 else (640, 480)
    offset = 738 if model_200 else 736
    header = bytearray(offset)
    header[:4] = b"qktn"
    header[5] = model_200
    dimensions = (width, height) if model_200 else (height, width)
    struct.pack_into(">HHIH", header, 544, *dimensions, 0, 30 if model_200 else 0)
    return header + radc(width, height, 5)


def kodak(model, offset, literal_bits):
    width, height = 768, 512
    stream = radc(width, height, literal_bits)
    fields = [
        (256, 4, 1, width), (257, 4, 1, height), (258, 3, 1, 12),
        (259, 3, 1, 1), (262, 3, 1, 32803), (271, 2, 6, "make"),
        (272, 2, 5, "model"), (273, 4, 1, offset), (277, 3, 1, 1),
        (278, 4, 1, height), (279, 4, 1, len(stream)),
        (33422, 1, 4, b"\0\1\1\2"), (0x9102, 4, 1, 243 if literal_bits == 6 else 0),
    ]
    header, _ = tiff(fields, {"make": b"Kodak\0", "model": model}, "<")
    return header.ljust(offset, b"\0") + stream


if __name__ == "__main__":
    write_fixtures(WORK / "part14-radc", [
        ("quicktake-150.qtk", quicktake(False)),
        ("quicktake-200.qtk", quicktake(True)),
        ("kodak-dc50.kdc", kodak(b"DC50\0", 19712, 6)),
        ("fotoman-pixtura.pxn", b"PXN".ljust(3632, b"\0") + radc(768, 512, 5)),
        ("kodak-dc40.kdc", kodak(b"DC40\0", 1152, 5)),
    ])
