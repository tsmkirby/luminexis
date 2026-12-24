"""Find corpus files whose GPS latitude/longitude are non-zero."""
import struct
import sys
from pathlib import Path

TYPE_SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8}


def read_ifd(data, base, offset, order, end):
    fmt = "<" if order == b"II" else ">"
    values = {}
    if base + offset + 2 > end:
        return values, 0
    count = struct.unpack_from(fmt + "H", data, base + offset)[0]
    for index in range(count):
        entry = base + offset + 2 + index * 12
        if entry + 12 > end:
            break
        tag, kind, n = struct.unpack_from(fmt + "HHI", data, entry)
        width = TYPE_SIZES.get(kind)
        if width is None:
            continue
        size = width * n
        if size <= 4:
            payload = data[entry + 8:entry + 8 + size]
        else:
            start = base + struct.unpack_from(fmt + "I", data, entry + 8)[0]
            payload = data[start:start + size]
        values[tag] = (kind, payload)
    return values, count


def rationals(payload, fmt):
    out = []
    for i in range(0, len(payload) - 7, 8):
        num, den = struct.unpack_from(fmt + "II", payload, i)
        out.append(num / den if den else 0.0)
    return out


def gps_of(path):
    data = path.read_bytes()[:4_000_000]
    order = None
    base = 0
    if data[:2] in (b"II", b"MM"):
        order = data[:2]
    elif data[:15] == b"FUJIFILMCCD-RAW":
        base, _ = struct.unpack_from(">II", data, 84)
        order = b"II"
    elif data[:2] == b"\xff\xd8":
        pos = 2
        while pos + 4 < len(data):
            kind = data[pos + 1]
            size = struct.unpack_from(">H", data, pos + 2)[0]
            if kind == 0xE1 and data[pos + 4:pos + 10] == b"Exif\0\0":
                base = pos + 10
                order = data[base:base + 2]
                break
            if kind in (0xDA, 0xD9):
                break
            pos += 2 + size
    if order is None:
        return None
    fmt = "<" if order == b"II" else ">"
    try:
        magic, first = struct.unpack_from(fmt + "HI", data, base + 2)
    except struct.error:
        return None
    if magic != 42:
        return None
    tags, _ = read_ifd(data, base, first, order, len(data))
    gps_pointer = tags.get(0x8825)
    if not gps_pointer:
        return None
    offset = struct.unpack_from(fmt + "I", gps_pointer[1])[0]
    gps, _ = read_ifd(data, base, offset, order, len(data))
    if 2 not in gps or 4 not in gps:
        return None
    lat = rationals(gps[2][1], fmt)
    lon = rationals(gps[4][1], fmt)
    ref = gps.get(1, (0, b""))[1].decode("latin-1", "replace").strip("\0")
    lonref = gps.get(3, (0, b""))[1].decode("latin-1", "replace").strip("\0")
    return ref, lat, lonref, lon


def main():
    root = Path(sys.argv[1])
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        try:
            result = gps_of(path)
        except (struct.error, ValueError):
            continue
        if not result:
            continue
        ref, lat, lonref, lon = result
        degrees_lat = lat[0] + lat[1] / 60 + lat[2] / 3600 if len(lat) == 3 else 0
        degrees_lon = lon[0] + lon[1] / 60 + lon[2] / 3600 if len(lon) == 3 else 0
        if degrees_lat or degrees_lon:
            print(f"{path.relative_to(root)}  {ref}{degrees_lat:.5f} {lonref}{degrees_lon:.5f}")


if __name__ == "__main__":
    main()
