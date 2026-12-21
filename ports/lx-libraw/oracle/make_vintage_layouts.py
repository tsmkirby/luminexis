"""Build non-TIFF and Phase One word fixtures from the bundled LibRaw layouts."""
import hashlib
import json
import random
import struct

from make_legacy_layouts import HEIGHT, WIDTH, WORK, tiff


def samples(width, height, mask):
    return [(13 * x + 37 * y + (x ^ y)) & mask
            for y in range(height) for x in range(width)]


def raw10_row(values):
    row = bytearray()
    for start in range(0, len(values), 4):
        group = values[start:start + 4]
        row.extend(value >> 2 for value in group)
        row.append(sum((value & 3) << (2 * i) for i, value in enumerate(group)))
    return row


def nokia(bits, legacy=False):
    width = WIDTH
    height = HEIGHT
    # The advertised active height excludes leading sensor rows.
    raw_height = height if legacy else height + 2
    if bits == 8:
        stream = bytes(samples(width, raw_height, 255))
    else:
        pixels = samples(width, raw_height, 1023)
        stream = bytearray()
        for start in range(0, len(pixels), width):
            row = raw10_row(pixels[start:start + width])
            if not legacy:
                row = b"".join(row[i:i + 4][::-1] for i in range(0, len(row), 4))
            stream.extend(row)
    header = bytearray(512)
    if legacy:
        header[:6] = b"\0\x01\0\x01\0@"
        header[6:22] = b"Nokia\0\0\0TestRaw\0"
        struct.pack_into(">4H", header, 38, len(header), 0, width, raw_height)
    else:
        header[:8] = b"NOKIARAW"
        struct.pack_into("<IIHH", header, 300, len(header), len(stream), width, height)
    return header + stream


def rollei():
    width, height = 1316, 1032
    header = b"DSC-Image\nHDR=256\nX  =1316\nY  =1032\nTX =4\nTY =4\nEOHD\n"
    pixels = samples(width, height, 1023)
    split = len(pixels) * 5 // 8
    stream = bytearray()
    for i in range(len(pixels) // 8):
        a, b, c = pixels[split + 3 * i:split + 3 * i + 3]
        extra = a << 20 | b << 10 | c
        for j, primary in enumerate(pixels[5 * i:5 * i + 5]):
            stream.extend(struct.pack(">H", primary | (extra >> (24 - 6 * j) & 63) << 10))
    return header.ljust(256 + 4 * 4 * 2, b"\0") + stream


def cine(bits, cfa):
    # Two frame entries, each pointing to its own eight-byte image preamble.
    bitmap, setup, offsets, images = 44, 84, 2048, 2064
    header = bytearray(images)
    struct.pack_into("<2sHHH9I", header, 0, b"CI", 44, 2, 1,
                     0, 2, 0, 2, bitmap, setup, offsets, 1700000000, 0)
    struct.pack_into("<IIIHH", header, bitmap, 40, WIDTH, HEIGHT, 1, bits)
    struct.pack_into("<I", header, setup + 792, 99)
    struct.pack_into("<I", header, setup + 808, cfa)
    struct.pack_into("<IffI", header, setup + 884, 0, 1.5, 1.25, bits)
    frames = []
    for frame in range(2):
        pixels = samples(WIDTH, HEIGHT, (1 << bits) - 1)
        if frame:
            pixels.reverse()
        raster = bytes(pixels) if bits == 8 else struct.pack(f"<{len(pixels)}H", *pixels)
        frames.append(struct.pack("<II", 8, len(raster)) + raster)
    struct.pack_into("<QQ", header, offsets, images, images + len(frames[0]))
    return header + b"".join(frames)


def broadcom(model, size):
    make = b"RaspberryPi\0"
    fields = [(271, 2, len(make), "make"), (272, 2, len(model), "model")]
    exif = b"Exif\0\0" + tiff(fields, {"make": make, "model": model}, "<")[0]
    sof = struct.pack(">BHHB3B", 8, 32, 32, 1, 1, 0x11, 0)
    jpeg = (b"\xff\xd8\xff\xe1" + struct.pack(">H", len(exif) + 2) + exif
            + b"\xff\xc0" + struct.pack(">H", len(sof) + 2) + sof + b"\xff\xda")
    trailer = bytearray(size)
    trailer[:4] = b"BRCM"
    padding = 16
    struct.pack_into("<HHHH", trailer, 0xd0, WIDTH, HEIGHT, padding, 4)
    stride = (((WIDTH + padding) * 5 + 3) // 4 + 31) & ~31
    pixels = samples(WIDTH, HEIGHT, 1023)
    for y in range(HEIGHT):
        row = raw10_row(pixels[y * WIDTH:(y + 1) * WIDTH])
        start = 0x8000 + y * stride
        trailer[start:start + len(row)] = row
        trailer[start + len(row):start + stride] = b"\xa7" * (stride - len(row))
    return jpeg + trailer


def phase_one(fmt, order):
    entries = 7
    data_offset = 20 + entries * 16
    mask = {0: 0xffff, 1: 0x5555, 2: 0x1354}[fmt]
    keys = (0x27e1, 0x5ca6)
    pixels = samples(WIDTH, HEIGHT, 0xffff)
    words = []
    for i in range(0, len(pixels), 2):
        a, b = pixels[i:i + 2]
        if fmt:
            a, b = ((a & mask) | (b & ~mask)) ^ keys[0], ((b & mask) | (a & ~mask)) ^ keys[1]
        words.extend((a, b))
    header = (b"IIII" if order == "<" else b"MMMM")
    header += struct.pack(order + "4I", 0x52617700, 12, entries, 0)
    for tag, value, size in [
        (0x108, WIDTH, 4), (0x109, HEIGHT, 4), (0x10c, WIDTH, 4),
        (0x10d, HEIGHT, 4), (0x10e, fmt, 4), (0x10f, data_offset, len(words) * 2),
    ]:
        header += struct.pack(order + "4I", tag, 4, size, value)
    header += struct.pack(order + "3I2H", 0x112, 4, 4, *keys)
    return header + struct.pack(f"{order}{len(words)}H", *words)


def smal(version, holes=0):
    width, height = 96, 48
    random_bytes = random.Random(91 + version)
    stream = random_bytes.randbytes(width * height)
    if version == 6:
        header = bytearray(129)
        header[2] = version
        struct.pack_into("<IHHH", header, 8, len(header) + len(stream), height, width, 128)
    else:
        header = bytearray(129)
        header[2] = version
        chunk = len(stream) // 2
        stream = stream[:chunk] + b"\0" + stream[chunk:]
        struct.pack_into("<IIHH", header, 3, len(header) + len(stream), 128, height, width)
        struct.pack_into("<IB", header, 67, 96, 2)
        header[78] = holes
        struct.pack_into("<I", header, 88, len(stream) + 1)
        struct.pack_into("<4I", header, 96, 0, 0, width * height // 2, chunk + 1)
    return header + stream


def imacon(rgb):
    order = ">" if rgb else "<"
    channels = 3 if rgb else 1
    pixels = samples(WIDTH * channels, HEIGHT, 65535)
    raster = struct.pack(f"{order}{len(pixels)}H", *pixels)
    info = bytearray(244 if rgb else 282)
    setup = 0 if rgb else 38
    struct.pack_into(order + "6I", info, setup + 40, WIDTH, HEIGHT, 0, 0, 0, 0)
    struct.pack_into(order + "3f", info, setup + 116, 1.2, 1.0, 1.5)
    if rgb:
        struct.pack_into(">H", info, setup + 242, 128)
    fields = [
        (0xb4c3, 7, len(raster), "raster"),
        (0xb4c2 if rgb else 0xb4c7, 7, len(info), "info"),
    ]
    return tiff(fields, {"raster": raster, "info": info}, order)[0]


def sinar_four_shot():
    fields = [
        (254, 4, 1, 0), (256, 4, 1, WIDTH), (257, 4, 1, HEIGHT),
        (258, 3, 1, 16), (259, 3, 1, 1), (262, 3, 1, 32803),
        (271, 2, 6, "make"), (277, 3, 1, 1), (322, 4, 1, WIDTH),
        (323, 4, 1, HEIGHT), (324, 4, 4, "offsets"), (325, 4, 4, "counts"),
        (33422, 1, 4, b"\x00\x01\x01\x02"),
    ]
    area = WIDTH * HEIGHT
    raster = samples(WIDTH, HEIGHT, 1023)
    planes = [struct.pack(f">{area}H", *(p + 1024 * i for p in raster)) for i in range(4)]
    chunks = {"make": b"Sinar\0", "offsets": bytes(16),
              "counts": struct.pack(">4I", *([area * 2] * 4)), "raw": b"".join(planes)}
    result, offsets = tiff(fields, chunks, ">")
    struct.pack_into(">4I", result, offsets["offsets"], *(offsets["raw"] + area * 2 * i for i in range(4)))
    return result


def write_fixtures(directory, fixtures):
    directory.mkdir(parents=True, exist_ok=True)
    manifest = []
    for name, data in fixtures:
        (directory / name).write_bytes(data)
        manifest.append({"file": name, "sha256": hashlib.sha256(data).hexdigest()})
    (directory / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")


def quicktake(width, height, portrait):
    offset = 738 if portrait else 736
    header = bytearray(offset)
    header[:4] = b"qktk"
    dimensions = (width, height) if portrait else (height, width)
    struct.pack_into(">HHIH", header, 544, *dimensions, 0, 30 if portrait else 0)
    size = (width * height * 3 + 7) // 8
    return header + random.Random(100 + width).randbytes(size + 16)


def ciff_metadata(order, color_space):
    def directory(records, prefix=b""):
        heap = bytearray(prefix)
        entries = bytearray(struct.pack(order + "H", len(records)))
        for tag, payload in records:
            if isinstance(payload, int):
                entries.extend(struct.pack(order + "HII", tag, payload, 0))
            else:
                entries.extend(struct.pack(order + "HII", tag, len(payload), len(heap)))
                heap.extend(payload)
        return heap + entries + struct.pack(order + "I", len(heap))

    camera = directory([
        (0x080a, b"Canon\0Canon EOS D30\0"),
        (0x0810, b"Fixture Artist\0" + bytes(50)),
        (0x080b, b"Firmware Version  1.2.3\0"),
        (0x1031, struct.pack(order + "23H", 0, 128, 96, *([0] * 20))),
        (0x1810, struct.pack(order + "IIfI", 128, 96, 1., 0)),
        (0x1835, struct.pack(order + "I", 0)),
        (0x102a, struct.pack(order + "8H", 0, 5, 127, 0, 183, 247, 0, 1) + bytes(34)),
        (0x580b, 0x12400035),
        (0x5029, (1600 << 16) | 2),
        (0x5813, 0x3f800000),
        (0x5814, 0x4099999a),
        (0x5817, 13),
        (0x10b4, struct.pack(order + "H", color_space)),
    ])
    return (b"II" if order == "<" else b"MM") + struct.pack(order + "I", 26) + b"HEAPCCDR" + bytes(12) + directory([(0x3004, camera)], bytes(0x4000))


def main():
    write_fixtures(WORK / "part9-layouts", [
        ("nokia-byte.raw", nokia(8)),
        ("nokia-reversed.raw", nokia(10)),
        ("nokia-legacy.raw", nokia(10, legacy=True)),
        ("rollei.dsc", rollei()),
        ("phantom-8.cine", cine(8, 3)),
        ("phantom-16.cine", cine(16, 4)),
        ("broadcom-ov5647.jpg", broadcom(b"RP_OV5647\0", 0x61B800)),
        ("broadcom-imx219.jpg", broadcom(b"RP_imx219\0", 0x9CB600)),
        ("phase-one-0.iiq", phase_one(0, "<")),
        ("phase-one-1.iiq", phase_one(1, "<")),
        ("phase-one-2.iiq", phase_one(2, ">")),
        ("smal-v6.raw", smal(6)),
        ("smal-v9.raw", smal(9)),
        ("imacon-cfa.fff", imacon(False)),
        ("imacon-rgb.fff", imacon(True)),
        ("sinar-four-shot.sti", sinar_four_shot()),
    ])
    write_fixtures(WORK / "part9-smal-holes", [("smal-v9-holes.raw", smal(9, 0b0010_1000))])
    write_fixtures(WORK / "part11-quicktake", [
        ("quicktake-full.qtk", quicktake(640, 480, False)),
        ("quicktake-portrait.qtk", quicktake(321, 241, True)),
    ])
    write_fixtures(WORK / "part11-rd175", [
        ("rd175.mdc", bytes(513) + random.Random(175).randbytes(1138688 - 513)),
    ])
    write_fixtures(WORK / "part11-ciff-metadata", [
        ("ciff-srgb-le.crw", ciff_metadata("<", 1)),
        ("ciff-adobe-rgb-be.crw", ciff_metadata(">", 2)),
    ])


if __name__ == "__main__":
    main()
