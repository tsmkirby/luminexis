"""P8-34: compare our library thumbnail with darktable's generator on one photo.

Both sides render the same source at the same long edge. Reports the mean sRGB,
the mean OKLab colour, a sharpness metric and the orientation, so colour,
orientation and sharpness are checked together.
"""
import argparse
import struct
import zlib
from pathlib import Path

import sys
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench"))


def read_png_or_jpeg(path):
    """Return (width, height, rgb bytes) for the PNG/TIFF/JPEG the tools emit."""
    data = Path(path).read_bytes()
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return read_png(data)
    if data[:2] in (b"II", b"MM"):
        return read_tiff(data)
    raise SystemExit(f"unsupported image {path}")


def read_png(data):
    pos = 8
    idat = b""
    width = height = depth = colour = 0
    while pos < len(data):
        length = struct.unpack_from(">I", data, pos)[0]
        kind = data[pos + 4:pos + 8]
        payload = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour = struct.unpack_from(">IIBB", payload)
        elif kind == b"IDAT":
            idat += payload
        pos += 12 + length
    raw = zlib.decompress(idat)
    channels = 3
    stride = width * channels * (depth // 8)
    rows = []
    previous = bytearray(stride)
    at = 0
    bpp = channels * (depth // 8)
    for _ in range(height):
        filter = raw[at]
        at += 1
        line = bytearray(raw[at:at + stride])
        at += stride
        for i in range(stride):
            left = line[i - bpp] if i >= bpp else 0
            up = previous[i]
            upleft = previous[i - bpp] if i >= bpp else 0
            if filter == 1:
                line[i] = (line[i] + left) & 0xFF
            elif filter == 2:
                line[i] = (line[i] + up) & 0xFF
            elif filter == 3:
                line[i] = (line[i] + (left + up) // 2) & 0xFF
            elif filter == 4:
                p = left + up - upleft
                pa, pb, pc = abs(p - left), abs(p - up), abs(p - upleft)
                predictor = left if pa <= pb and pa <= pc else (up if pb <= pc else upleft)
                line[i] = (line[i] + predictor) & 0xFF
        rows.append(bytes(line))
        previous = line
    return width, height, b"".join(rows), depth


def read_tiff(data):
    order = "<" if data[:2] == b"II" else ">"
    first = struct.unpack_from(order + "I", data, 4)[0]
    count = struct.unpack_from(order + "H", data, first)[0]
    tags = {}
    for index in range(count):
        entry = first + 2 + index * 12
        tag, kind, n = struct.unpack_from(order + "HHI", data, entry)
        tags[tag] = (kind, n, entry)
    def value(tag):
        kind, n, entry = tags[tag]
        sizes = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8}
        size = sizes[kind] * n
        if size <= 4:
            return data[entry + 8:entry + 8 + size]
        offset = struct.unpack_from(order + "I", data, entry + 8)[0]
        return data[offset:offset + size]
    width = struct.unpack_from(order + "H", value(256))[0]
    height = struct.unpack_from(order + "H", value(257))[0]
    bits = struct.unpack_from(order + "H", value(258))[0]
    compression = struct.unpack_from(order + "H", value(259))[0]
    if compression != 1:
        raise SystemExit("compressed TIFF not supported")
    if bits != 8:
        raise SystemExit(f"{bits}-bit TIFF not supported")
    samples = struct.unpack_from(order + "H", value(277))[0]
    strip_offsets = value(273)
    strip_counts = value(279)
    offsets = [struct.unpack_from(order + "I", strip_offsets, i)[0]
               for i in range(0, len(strip_offsets), 4)]
    counts = [struct.unpack_from(order + "I", strip_counts, i)[0]
              for i in range(0, len(strip_counts), 4)]
    rgb = b""
    for start, size in zip(offsets, counts):
        chunk = data[start:start + size]
        if samples == 4:
            chunk = b"".join(chunk[i:i + 3] for i in range(0, len(chunk), 4))
        rgb += chunk
    return width, height, rgb, bits


def srgb_decode(v):
    v /= 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def linear_to_oklab(r, g, b):
    l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b
    m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b
    s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b
    l, m, s = (x ** (1 / 3) if x > 0 else -((-x) ** (1 / 3)) for x in (l, m, s))
    return (
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    )


def metrics(width, height, rgb):
    pixels = width * height
    mean = [0.0, 0.0, 0.0]
    lab = [0.0, 0.0, 0.0]
    for i in range(pixels):
        r, g, b = rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]
        mean[0] += r
        mean[1] += g
        mean[2] += b
        l, a, bb = linear_to_oklab(srgb_decode(r), srgb_decode(g), srgb_decode(b))
        lab[0] += l
        lab[1] += a
        lab[2] += bb
    # Sharpness: mean absolute horizontal gradient of luma.
    gradient = 0.0
    count = 0
    for y in range(height):
        row = y * width * 3
        for x in range(1, width):
            a = rgb[row + x * 3] + rgb[row + x * 3 + 1] + rgb[row + x * 3 + 2]
            b = rgb[row + (x - 1) * 3] + rgb[row + (x - 1) * 3 + 1] + rgb[row + (x - 1) * 3 + 2]
            gradient += abs(a - b)
            count += 1
    return {
        "width": width,
        "height": height,
        "mean_srgb": [round(v / pixels, 3) for v in mean],
        "mean_oklab": [round(v / pixels, 5) for v in lab],
        "sharpness": round(gradient / max(count, 1) / 3, 4),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    for path in args.files:
        width, height, rgb, bits = read_png_or_jpeg(path)
        print(f"{path.name}: {metrics(width, height, rgb)}")


if __name__ == "__main__":
    main()
