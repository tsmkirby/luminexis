"""P8-34: list corpus files whose EXIF orientation is not 1."""
import struct
import sys
from pathlib import Path

TYPE_SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8}


def orientation(data):
    base = 0
    order = None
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
    count = struct.unpack_from(fmt + "H", data, base + first)[0]
    for index in range(count):
        entry = base + first + 2 + index * 12
        tag, kind, n = struct.unpack_from(fmt + "HHI", data, entry)
        if tag == 0x0112:
            return struct.unpack_from(fmt + "H", data, entry + 8)[0]
    return 1


def main():
    root = Path(sys.argv[1])
    found = 0
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        try:
            value = orientation(path.read_bytes()[:200000])
        except (struct.error, ValueError):
            continue
        if value is not None and value != 1:
            found += 1
            print(f"orientation {value}: {path.relative_to(root)}")
    print(f"{found} files")


if __name__ == "__main__":
    main()
