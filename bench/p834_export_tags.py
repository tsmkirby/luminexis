"""P8-34: dump container structure and metadata tags of an exported image.

Independent of the application's own readers: this parses the raw bytes of a
JPEG, TIFF or PNG so the two exporters can be compared tag by tag.
"""

import argparse
import json
from pathlib import Path
import struct
import zlib


TYPE_SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8, 13: 4}
TYPE_NAMES = {
    1: "BYTE", 2: "ASCII", 3: "SHORT", 4: "LONG", 5: "RATIONAL", 6: "SBYTE", 7: "UNDEFINED",
    8: "SSHORT", 9: "SLONG", 10: "SRATIONAL", 11: "FLOAT", 12: "DOUBLE", 13: "IFD",
}

# Tags whose value is a clock, a path or a private blob: reported but not compared.
VOLATILE = {306, 0x0132, 269, 0x00fe, 0x0112, 700, 33723, 34675, 0x02bc, 0x83bb}


def be16(data, at):
    return struct.unpack_from(">H", data, at)[0]


def be32(data, at):
    return struct.unpack_from(">I", data, at)[0]


def le16(data, at):
    return struct.unpack_from("<H", data, at)[0]


def le32(data, at):
    return struct.unpack_from("<I", data, at)[0]


def tiff_tags(data, base, end, order):
    """Yield (ifd name, tag, type, count, payload) for a TIFF structure at base."""
    if order == "II":
        u16, u32 = le16, le32
    else:
        u16, u32 = be16, be32
    magic, first = struct.unpack_from(("<" if order == "II" else ">") + "HI", data, base + 2)
    if magic != 42:
        raise ValueError(f"bad TIFF magic {magic}")
    seen = set()
    queue = [("IFD0", first)]
    while queue:
        name, offset = queue.pop(0)
        if offset in seen or base + offset + 2 > end:
            continue
        seen.add(offset)
        count = u16(data, base + offset)
        if base + offset + 2 + count * 12 > end:
            raise ValueError("directory overruns the segment")
        for index in range(count):
            entry = base + offset + 2 + index * 12
            tag, kind, n = struct.unpack_from(("<" if order == "II" else ">") + "HHI", data, entry)
            width = TYPE_SIZES.get(kind)
            if width is None:
                yield name, tag, kind, n, None
                continue
            size = width * n
            if size <= 4:
                payload = data[entry + 8:entry + 8 + size]
            else:
                start = base + u32(data, entry + 8)
                payload = data[start:start + size] if start + size <= end else b""
            if tag in (0x8769, 0x8825, 0xA005):
                child = u32(data, entry + 8)
                queue.append(({0x8769: "Photo", 0x8825: "GPS", 0xA005: "Interop"}[tag], child))
            yield name, tag, kind, n, payload
        following = u16(data, base + offset + 2 + count * 12)
        if following and name == "IFD0":
            queue.append(("IFD1", following))


def describe(kind, payload):
    if payload is None:
        return None
    if kind == 2:
        return payload.split(b"\0")[0].decode("latin-1", "replace")
    if kind in (1, 6, 7):
        return payload[:32].hex()
    if kind in (3, 8):
        return [struct.unpack_from("<h" if kind == 8 else "<H", payload, i)[0]
                for i in range(0, len(payload) - 1, 2)][:16]
    if kind in (4, 9):
        fmt = "<i" if kind == 9 else "<I"
        return [struct.unpack_from(fmt, payload, i)[0] for i in range(0, len(payload) - 3, 4)][:16]
    if kind in (5, 10):
        fmt = "<i" if kind == 10 else "<I"
        return [(struct.unpack_from(fmt, payload, i)[0], struct.unpack_from(fmt, payload, i + 4)[0])
                for i in range(0, len(payload) - 7, 8)][:8]
    if kind == 11:
        return [struct.unpack_from("<f", payload, i)[0] for i in range(0, len(payload) - 3, 4)][:8]
    return payload[:16].hex()


def jpeg(data):
    out = {"container": "jpeg", "markers": [], "tags": {}, "icc_bytes": 0}
    pos = 2
    icc = b""
    while pos + 4 <= len(data):
        if data[pos] != 0xFF:
            break
        kind = data[pos + 1]
        if kind in (0xDA, 0xD9):
            out["markers"].append(f"{kind:02X}")
            break
        length = be16(data, pos + 2)
        payload = data[pos + 4:pos + 2 + length]
        label = f"{kind:02X}"
        if kind == 0xE1 and payload[:6] == b"Exif\0\0":
            label = "E1:Exif"
            for name, tag, k, n, value in tiff_tags(payload, 6, len(payload), "II" if payload[6:8] == b"II" else "MM"):
                out["tags"][f"{name}:{tag}"] = [TYPE_NAMES.get(k, k), n, describe(k, value)]
        elif kind == 0xE1 and payload.startswith(b"http://ns.adobe.com/xap/1.0/\0"):
            label = "E1:XMP"
            out["xmp"] = payload[29:].decode("utf-8", "replace")
        elif kind == 0xE2 and payload.startswith(b"ICC_PROFILE\0"):
            label = "E2:ICC"
            icc += payload[14:]
        elif kind == 0xED:
            label = "ED:IPTC"
            out["iptc_bytes"] = len(payload)
        elif kind == 0xE0:
            label = "E0:JFIF"
            if len(payload) >= 12:
                out["jfif"] = {
                    "unit": payload[7],
                    "density": [be16(payload, 8), be16(payload, 10)],
                }
        out["markers"].append(label)
        pos += 2 + length
    out["icc_bytes"] = len(icc)
    if icc:
        out["icc_header"] = {
            "size": be32(icc, 0),
            "class": icc[12:16].decode("latin-1"),
            "space": icc[16:20].decode("latin-1"),
            "pcs": icc[20:24].decode("latin-1"),
        }
    scan = data.find(b"\xff\xc0")
    if scan < 0:
        scan = data.find(b"\xff\xc2")
    if scan >= 0:
        precision = data[scan + 4]
        height, width = struct.unpack_from(">HH", data, scan + 5)
        components = data[scan + 9]
        sampling = []
        for c in range(components):
            at = scan + 10 + c * 3
            sampling.append(f"{data[at + 1] >> 4}x{data[at + 1] & 15}")
        out["frame"] = {"precision": precision, "width": width, "height": height, "sampling": sampling}
    return out


def tiff(data):
    order = data[:2].decode("latin-1")
    out = {"container": "tiff", "tags": {}, "order": order}
    for name, tag, kind, n, value in tiff_tags(data, 0, len(data), order):
        out["tags"][f"{name}:{tag}"] = [TYPE_NAMES.get(kind, kind), n, describe(kind, value)]
        if tag == 34675 and value:
            out["icc_bytes"] = len(value)
            out["icc_header"] = {
                "size": be32(value, 0),
                "class": value[12:16].decode("latin-1"),
                "space": value[16:20].decode("latin-1"),
                "pcs": value[20:24].decode("latin-1"),
            }
        if tag == 700 and value:
            out["xmp"] = value.decode("utf-8", "replace")
        if tag == 33723:
            out["iptc_bytes"] = n
    return out


def png(data):
    out = {"container": "png", "chunks": [], "tags": {}}
    pos = 8
    while pos + 8 <= len(data):
        length = be32(data, pos)
        kind = data[pos + 4:pos + 8].decode("latin-1")
        payload = data[pos + 8:pos + 8 + length]
        out["chunks"].append(f"{kind}:{length}")
        if kind == "IHDR":
            width, height, depth, colour = struct.unpack_from(">IIBB", payload)
            out["header"] = {"width": width, "height": height, "depth": depth, "colour": colour}
        elif kind == "iCCP":
            split = payload.index(b"\0")
            label, method = payload[:split], payload[split + 1]
            out["icc_name"] = label.decode("latin-1")
            out["icc_method"] = method
            profile = zlib.decompress(payload[split + 2:])
            out["icc_bytes"] = len(profile)
            out["icc_header"] = {
                "size": be32(profile, 0),
                "class": profile[12:16].decode("latin-1"),
                "space": profile[16:20].decode("latin-1"),
                "pcs": profile[20:24].decode("latin-1"),
            }
        elif kind == "eXIf":
            for name, tag, k, n, value in tiff_tags(payload, 0, len(payload),
                                                   "II" if payload[:2] == b"II" else "MM"):
                out["tags"][f"{name}:{tag}"] = [TYPE_NAMES.get(k, k), n, describe(k, value)]
        elif kind == "iTXt":
            out.setdefault("text", []).append(payload.split(b"\0")[0].decode("latin-1"))
            if payload.startswith(b"XML:com.adobe.xmp"):
                out["xmp"] = payload.split(b"\0\0\0", 1)[-1].decode("utf-8", "replace")
        elif kind == "zTXt":
            out.setdefault("text", []).append(payload.split(b"\0")[0].decode("latin-1"))
            out.setdefault("text_zlib", []).append(payload.split(b"\0")[0].decode("latin-1"))
        elif kind == "tEXt":
            out.setdefault("text", []).append(payload.split(b"\0")[0].decode("latin-1"))
        elif kind == "cICP":
            out["cicp"] = list(payload)
        pos += 12 + length
    return out


def dump(path):
    data = Path(path).read_bytes()
    suffix = Path(path).suffix.lower()
    if suffix in (".jpg", ".jpeg"):
        result = jpeg(data)
    elif suffix in (".tif", ".tiff"):
        result = tiff(data)
    elif suffix == ".png":
        result = png(data)
    else:
        raise SystemExit(f"unsupported {path}")
    result["bytes"] = len(data)
    return result


def summarise(tag_map, skip_volatile=True):
    rows = []
    for key in sorted(tag_map, key=lambda k: (k.split(":")[0], int(k.split(":")[1]))):
        group, number = key.split(":")
        number = int(number)
        if skip_volatile and number in VOLATILE:
            rows.append(f"{group}:{number} (volatile)")
            continue
        rows.append(f"{group}:{number} = {tag_map[key]}")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--json", type=Path, help="Write the full dump here")
    args = parser.parse_args()
    dumps = {str(path): dump(path) for path in args.files}
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(dumps, indent=1, sort_keys=True), encoding="utf-8")
    for path, result in dumps.items():
        print(f"=== {path}")
        for key in ("bytes", "container", "markers", "chunks", "header", "frame", "jfif",
                    "icc_bytes", "icc_header", "icc_name", "cicp", "text", "iptc_bytes", "order"):
            if key in result:
                print(f"  {key}: {result[key]}")
        print(f"  xmp: {len(result.get('xmp', ''))} chars")
        for row in summarise(result["tags"]):
            print(f"    {row}")


if __name__ == "__main__":
    main()
