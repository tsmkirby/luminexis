"""Build independent legacy sensor branch fixtures under target/p491."""
import hashlib
import json
from pathlib import Path
import struct


WIDTH = 640
HEIGHT = 480
WORK = Path(__file__).resolve().parents[1] / "target" / "p491" / "synthetic"


def samsung_strips():
    """Alternate predictor direction, length updates, and column parity."""
    rows = []
    offsets = []
    offset = 0
    for y in range(HEIGHT):
        row = []
        for x in range(0, WIDTH, 16):
            vertical = y >= 2 and (x // 16 + y) % 2 == 0
            row.append("1" if vertical else "0")
            if x == 0:
                row.append("11" * 4)
                row.extend(f"{length:04b}" for length in (2, 3, 4, 5))
            else:
                row.append("00" * 4)
            for i in range(16):
                color = 2 * (i // 8) + (i % 8) // 4
                length = (2, 3, 4, 5)[color]
                delta = (y + i) % 3 - 1 if x == 0 else 0
                row.append(f"{delta & ((1 << length) - 1):0{length}b}")
        bits = "".join(row)
        bits = bits.ljust((len(bits) + 31) // 32 * 32, "0")
        packed = b"".join(struct.pack("<I", int(bits[i:i + 32], 2))
                          for i in range(0, len(bits), 32))
        offsets.append(offset)
        rows.append(packed)
        offset += len(packed)
    return b"".join(rows), struct.pack(f"<{HEIGHT}I", *offsets)


def samsung_huffman():
    """Exercise signed differences and both row-parity predictor pairs."""
    order = [(3, 4), (3, 7), (2, 6), (2, 5), (4, 3), (6, 0), (7, 9),
             (8, 10), (9, 11), (10, 12), (10, 13), (5, 1), (4, 8), (4, 2)]
    offset = 0
    codes = {}
    for size, category in order:
        codes[category] = f"{offset >> (10 - size):0{size}b}"
        offset += 1 << (10 - size)
    rows = []
    for y in range(HEIGHT):
        seed = [8 + y % 2, 9 + y % 2] if y < 2 else [0, 0]
        for x in range(WIDTH):
            if x < 2:
                delta = seed[x]
            else:
                delta = (0, 1, 0, -1)[(x + y) % 4]
            size = abs(delta).bit_length()
            suffix = f"{delta if delta > 0 else ((1 << size) - 1) + delta:0{size}b}" if size else ""
            rows.append(codes[size] + suffix)
    bits = "".join(rows)
    bits = bits.ljust((len(bits) + 7) // 8 * 8, "0")
    stream = int(bits, 2).to_bytes(len(bits) // 8, "big")
    return stream, b""


def wrap_tiff(compression, stream, row_offsets):
    fields = [
        (254, 4, 1, 0),
        (256, 4, 1, WIDTH),
        (257, 4, 1, HEIGHT),
        (258, 3, 1, 12),
        (259, 4, 1, compression),
        (262, 3, 1, 32803),
        (271, 2, 8, "make"),
        (272, 2, 5, "model"),
        (273, 4, 1, "stream"),
        (277, 3, 1, 1),
        (278, 4, 1, HEIGHT),
        (279, 4, 1, len(stream)),
        (33422, 1, 4, b"\x00\x01\x01\x02"),
        (0xA010, 4, 1, "rows"),
    ]
    chunks = {"make": b"SAMSUNG\0", "model": b"NX10\0",
              "rows": row_offsets, "stream": stream}
    return tiff(fields, chunks, "<")[0]


def tiff(fields, chunks, order):
    location = 8 + 2 + 12 * len(fields) + 4
    offsets = {}
    for key, chunk in chunks.items():
        offsets[key] = location
        location += len(chunk)
    out = bytearray(b"II" if order == "<" else b"MM")
    out.extend(struct.pack(order + "HIH", 42, 8, len(fields)))
    for tag, kind, count, value in fields:
        out.extend(struct.pack(order + "HHI", tag, kind, count))
        if isinstance(value, str):
            value = offsets[value]
        if isinstance(value, bytes):
            out.extend(value)
        elif kind == 3 and count == 1:
            out.extend(struct.pack(order + "HH", value, 0))
        else:
            out.extend(struct.pack(order + "I", value))
    out.extend(bytes(4))
    for chunk in chunks.values():
        out.extend(chunk)
    return out, offsets


def words(order):
    return struct.pack(f"{order}{WIDTH * HEIGHT}H", *(
        64 + (17 * y + 11 * x) % 1024 for y in range(HEIGHT) for x in range(WIDTH)
    ))


def leaf_tiles():
    planes = b"1\0"
    name = b"CaptProf_number_of_planes".ljust(40, b"\0")
    packet = b"PKTS" + struct.pack(">I", 1) + name + struct.pack(">I", len(planes)) + planes
    tile_lines = 160
    tile_bytes = tile_lines * WIDTH * 2
    fields = [
        (254, 4, 1, 0), (256, 4, 1, WIDTH), (257, 4, 1, HEIGHT),
        (258, 3, 1, 16), (259, 3, 1, 1), (262, 3, 1, 32803),
        (271, 2, 5, "make"), (277, 3, 1, 1), (322, 4, 1, WIDTH),
        (323, 4, 1, tile_lines), (324, 4, 3, "offsets"), (325, 4, 3, "counts"),
        (33422, 1, 4, b"\x00\x01\x01\x02"), (34310, 7, len(packet), "packet"),
    ]
    chunks = {"make": b"Leaf\0", "offsets": bytes(12),
              "counts": struct.pack(">III", *([tile_bytes] * 3)),
              "packet": packet, "stream": words(">")}
    out, offsets = tiff(fields, chunks, ">")
    struct.pack_into(">III", out, offsets["offsets"],
                     *(offsets["stream"] + i * tile_bytes for i in range(3)))
    return out


def sinar_ia():
    meta_start = 12 + 3 * 16
    meta = bytes(20) + b"Sinar Test".ljust(64, b"\0")
    meta += struct.pack("<HHIHH", WIDTH, HEIGHT, 0, 32, 32)
    raw_start = meta_start + len(meta)
    raw = words("<")
    preview = bytes(32 * 32 * 3)
    header = b"PWAD" + struct.pack("<II", 3, 12)
    entries = struct.pack("<II8sII8sII8s", meta_start, len(meta), b"META",
                          raw_start, len(raw), b"RAW0",
                          raw_start + len(raw), len(preview), b"THUMB")
    return header + entries + meta + raw + preview


def main():
    directory = WORK / "part8-layouts"
    directory.mkdir(parents=True, exist_ok=True)
    manifest = []
    for name, data in [
        ("samsung-strip.srw", wrap_tiff(0x8002, *samsung_strips())),
        ("samsung-huffman.srw", wrap_tiff(0x8004, *samsung_huffman())),
        ("leaf-tiled.mos", leaf_tiles()),
        ("sinar-pwad.ia", sinar_ia()),
    ]:
        (directory / name).write_bytes(data)
        manifest.append({"file": name, "sha256": hashlib.sha256(data).hexdigest()})
    (directory / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
