"""Generate deterministic CRX branch cases without reading any source photos."""

import hashlib
import json
from pathlib import Path
import struct


def atom(tag, data):
    return struct.pack(">I4s", len(data) + 8, tag) + data


def record(marker, data):
    return struct.pack(">HH", marker, len(data)) + data


def next_k(k, code):
    quotient = code >> k
    return k - (code < ((1 << k) >> 1)) + (quotient > 2) + (quotient > 5)


class Bits:
    def __init__(self):
        self.bits = []

    def rice(self, code, k):
        self.bits.extend([0] * (code >> k))
        self.bits.append(1)
        self.bits.extend((code >> bit) & 1 for bit in reversed(range(k)))

    def finish(self):
        self.bits.extend([0] * (-len(self.bits) % 8))
        return bytes(
            sum(value << (7 - bit) for bit, value in enumerate(self.bits[start:start + 8]))
            for start in range(0, len(self.bits), 8)
        )


def constant_band(width, height, value, predicted, rounding=0, quant_delta=False):
    """Encode a nonzero constant plane with distinct entropy streams per mode."""
    stream = Bits()
    k = qk = 0
    previous_k = [0] * width
    for row in range(height):
        if quant_delta:
            q_code = 16 if row == 0 else 0
            stream.rice(q_code, qk)
            qk = next_k(qk, q_code)
        for col in range(width):
            if predicted:
                if col < width - 1 and (row > 0 or col == 0):
                    stream.bits.append(0)  # Explicitly end a flat run.
                first = row == 0 and (col == 0 or (rounding and col == width - 1))
                code = 2 * value if first else 0
            else:
                skip_zero = row == 0 and col == 0
                if skip_zero:
                    stream.bits.append(0)
                code = 2 * value - skip_zero

            stream.rice(code, k)
            k = next_k(k, code)
            if not predicted and row and col < width - 1 and previous_k[col + 1] > k + 1:
                k += 1
            else:
                k = min(k, 15)
            previous_k[col] = k
    return stream.finish()


def axis_bands(size, levels, has_previous, has_next):
    # Interior fixtures have tile size 24. For this residue both high and
    # low bands have one trailing coefficient at every tested level.
    bands = []
    for _ in range(levels):
        low = (size + 1) // 2
        high = size // 2
        bands.append((low + has_next, high + has_previous + has_next))
        size = low
    return bands


def raw_media(width, height, tile_width, tile_height, planes, levels, partial, rounding):
    columns = (width + tile_width - 1) // tile_width
    rows = (height + tile_height - 1) // tile_height
    headers = bytearray()
    data = bytearray()
    for row in range(rows):
        for column in range(columns):
            w = min(width - column * tile_width, tile_width)
            h = min(height - row * tile_height, tile_height)
            tile_headers = bytearray()
            tile_payload = bytearray()
            if levels:
                xs = axis_bands(w, levels, column > 0, column + 1 < columns)
                ys = axis_bands(h, levels, row > 0, row + 1 < rows)
                shapes = [(xs[-1][0], ys[-1][0])]
                for (low_x, high_x), (low_y, high_y) in reversed(list(zip(xs, ys, strict=True))):
                    shapes.extend([(high_x, low_y), (low_x, high_y), (high_x, high_y)])
            else:
                shapes = [(w, h)]
            for plane in range(planes):
                band_headers = bytearray()
                payload = bytearray()
                for index, (band_width, band_height) in enumerate(shapes):
                    predicted = index == 0 and partial
                    quant_delta = bool(levels and index == 0)
                    value = plane + column + row + 1
                    if index == 0 or index % 3 == 2:
                        pixels = constant_band(
                            band_width, band_height, value, predicted, rounding, quant_delta,
                        )
                    else:
                        pixels = b""
                    flags = (index << 28) | (quant_delta << 27) | (4 << 19)
                    band_headers.extend(record(0xff03, struct.pack(">II", len(pixels), flags)))
                    payload.extend(pixels)
                flags = (plane << 4) | (partial << 3) | (rounding << 1)
                tile_headers.extend(record(0xff02, struct.pack(">IB3x", len(payload), flags)))
                tile_headers.extend(band_headers)
                tile_payload.extend(payload)
            index = row * columns + column
            headers.extend(record(0xff01, struct.pack(">IHH", len(tile_payload), index, 0)))
            headers.extend(tile_headers)
            data.extend(tile_payload)
    return bytes(headers), bytes(data)


def ifd0():
    tags = ((271, b"Canon\0"), (272, b"EOS R5\0"))
    offset = 8 + 2 + len(tags) * 12 + 4
    entries = bytearray()
    for tag, value in tags:
        entries.extend(struct.pack("<HHII", tag, 2, len(value), offset))
        offset += len(value)
    return b"II" + struct.pack("<HIH", 42, 8, len(tags)) + entries + b"\0" * 4 + b"".join(
        value for _, value in tags
    )


def fixture(width, height, tile_width, tile_height, planes, levels, encoding, layout, partial, rounding,
            median_bits=None):
    headers, body = raw_media(width, height, tile_width, tile_height, planes, levels, partial, rounding)
    scale = 2 if planes == 4 else 1
    flags = (0x80 if width > tile_width and levels else 0) | (0x40 if height > tile_height and levels else 0)
    compression = struct.pack(
        ">4xH2x4IBBBBI8x", 0x100, width * scale, height * scale,
        tile_width * scale, tile_height * scale, 14 if planes == 4 else 8,
        (planes << 4) | layout, (encoding << 4) | levels, flags, len(headers),
    )
    if median_bits is not None:
        compression = bytearray(compression.ljust(85, b"\0"))
        compression[32] = 0x80
        compression[56] = 0x40
        compression[84] = median_bits
    ftyp = atom(b"ftyp", b"crx \0\0\0\0crx ")
    mdat = atom(b"mdat", headers + body)
    stsz = atom(b"stsz", struct.pack(">III", 0, len(headers) + len(body), 1))
    co64 = atom(b"co64", struct.pack(">IIQ", 0, 1, len(ftyp) + 8))
    stsd = atom(b"stsd", struct.pack(">II", 0, 1) + atom(b"CRAW", b"\0" * 82 + atom(b"CMP1", compression)))
    hdlr = atom(b"hdlr", b"\0" * 8 + b"vide" + b"\0" * 12)
    track = atom(b"trak", atom(b"mdia", hdlr + atom(b"minf", atom(b"stbl", stsd + stsz + co64))))
    canon_uuid = bytes.fromhex("85c0b687820f11e08111f4ce462b6a48")
    return ftyp + mdat + atom(b"moov", atom(b"uuid", canon_uuid + atom(b"CMT1", ifd0())) + track)


def main():
    family = Path(__file__).resolve().parents[1] / "target" / "p491" / "synthetic" / "crx-modes"
    family.mkdir(parents=True, exist_ok=True)
    inputs = {
        "mono": (23, 25, 23, 25, 1, 0, 0, 0, True, 0),
        "signed": (23, 25, 23, 25, 4, 0, 1, 1, False, 0),
        "rounded-1": (23, 25, 23, 25, 4, 0, 0, 2, True, 1),
        "rounded-2": (23, 25, 23, 25, 4, 0, 0, 3, True, 2),
        "rounded-4": (23, 25, 23, 25, 4, 0, 0, 0, True, 3),
        "type3": (23, 25, 23, 25, 4, 0, 3, 1, False, 0),
        "type3-tiled-median": (47, 47, 24, 24, 4, 0, 3, 2, False, 0, 12),
        "tiles-level1": (47, 47, 24, 24, 4, 1, 3, 2, True, 0),
        "tiles-level2": (47, 47, 24, 24, 4, 2, 0, 3, True, 0),
        "tiles-level3": (47, 47, 24, 24, 4, 3, 0, 0, True, 0),
        "tiles-interior": (71, 71, 24, 24, 4, 3, 3, 3, True, 0),
    }
    manifest = []
    for name, params in inputs.items():
        data = fixture(*params)
        file = family / f"{name}.cr3"
        file.write_bytes(data)
        manifest.append({"file": file.name, "sha256": hashlib.sha256(data).hexdigest()})
    (family / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


if __name__ == "__main__":
    main()
