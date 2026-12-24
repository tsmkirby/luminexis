"""Find corpus RAW/JPEG files that carry GPS or person metadata."""
import struct
import sys
from pathlib import Path

TYPE_SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8}


def scan_tiff(data, base, end, order):
    """Return the tag numbers of IFD0 and its GPS/Photo children."""
    fmt = "<" if order == b"II" else ">"
    try:
        magic, first = struct.unpack_from(fmt + "HI", data, base + 2)
    except struct.error:
        return None
    if magic != 42:
        return None
    found = {}
    queue = [("IFD0", first)]
    seen = set()
    while queue:
        name, offset = queue.pop(0)
        if offset in seen or base + offset + 2 > end:
            continue
        seen.add(offset)
        try:
            count = struct.unpack_from(fmt + "H", data, base + offset)[0]
        except struct.error:
            return found
        for index in range(count):
            entry = base + offset + 2 + index * 12
            if entry + 12 > end:
                break
            tag, kind, n = struct.unpack_from(fmt + "HHI", data, entry)
            found.setdefault(name, set()).add(tag)
            if tag in (0x8769, 0x8825):
                child = struct.unpack_from(fmt + "I", data, entry + 8)[0]
                queue.append(({0x8769: "Photo", 0x8825: "GPS"}[tag], child))
    return found


def probe(path):
    data = path.read_bytes()[:2_000_000]
    tags = None
    if data[:2] in (b"II", b"MM"):
        tags = scan_tiff(data, 0, len(data), data[:2])
    elif data[:15] == b"FUJIFILMCCD-RAW":
        start, length = struct.unpack_from(">II", data, 84)
        tags = scan_tiff(data, start, min(len(data), start + length), b"II")
    elif data[:2] == b"\xff\xd8":
        pos = 2
        while pos + 4 < len(data):
            kind = data[pos + 1]
            size = struct.unpack_from(">H", data, pos + 2)[0]
            if kind == 0xE1 and data[pos + 4:pos + 10] == b"Exif\0\0":
                tags = scan_tiff(data, pos + 10, pos + 2 + size, data[pos + 10:pos + 12])
                break
            if kind in (0xDA, 0xD9):
                break
            pos += 2 + size
    return tags


def main():
    root = Path(sys.argv[1])
    hits = []
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.suffix.lower() not in (
                ".nef", ".nrw", ".cr2", ".cr3", ".crw", ".dng", ".arw", ".sr2", ".raf", ".orf",
                ".rw2", ".pef", ".srw", ".3fr", ".iiq", ".mos", ".erf", ".dcr", ".kdc", ".sti",
                ".mrw", ".rwl", ".jpg", ".jpeg", ".tif", ".tiff"):
            continue
        tags = probe(path)
        if not tags:
            continue
        gps = tags.get("GPS", set())
        if gps:
            hits.append((path, sorted(gps)))
            print(f"GPS  {path.relative_to(root)}  tags={sorted(gps)}")
    print(f"{len(hits)} files with GPS")


if __name__ == "__main__":
    main()
