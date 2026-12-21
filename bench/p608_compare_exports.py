"""Compare complete P6-08 exports and account for two wall-clock fields."""

import argparse
from collections import Counter
import hashlib
import mmap
from pathlib import Path
import struct
import zlib

from p608_corpus_metadata import profile
from p608_export_oracle import FORMATS, MODES, digest


ICC_CLOCK = slice(24, 36)
ICCP = b"iCCP"
EXIF = b"eXIf"


def tiff_entries(data, base, limit):
    order = {b"II": "<", b"MM": ">"}[bytes(data[base:base + 2])]
    magic, ifd = struct.unpack_from(order + "HI", data, base + 2)
    if magic != 42 or base + ifd + 2 > limit:
        raise ValueError("Invalid TIFF header")
    pos = base + ifd
    count, = struct.unpack_from(order + "H", data, pos)
    if pos + 2 + count * 12 > limit:
        raise ValueError("Invalid TIFF directory")
    for entry in range(pos + 2, pos + 2 + count * 12, 12):
        tag, kind, size, offset = struct.unpack_from(order + "HHII", data, entry)
        if (tag, kind) in ((306, 2), (34675, 1), (34675, 7)):
            start = entry + 8 if size <= 4 else base + offset
            if start + size > limit:
                raise ValueError("Invalid TIFF metadata offset")
            yield tag, start, size


def tiff_masks(data, base, limit, include_icc):
    for tag, start, size in tiff_entries(data, base, limit):
        if tag == 34675 and include_icc and size >= 128:
            yield start + ICC_CLOCK.start, start + ICC_CLOCK.stop, bytes(12)
        elif tag == 306 and size == 20 and data[start + 19] == 0:
            yield start, start + 19, b"0000:00:00 00:00:00"


def jpeg_segments(data):
    pos = 2
    while data[pos] == 0xff and data[pos + 1] not in (0xda, 0xd9):
        tag = data[pos + 1]
        size, = struct.unpack_from(">H", data, pos + 2)
        if size < 2:
            raise ValueError("Invalid JPEG marker length")
        yield tag, pos + 4, pos + 2 + size
        pos += 2 + size


def jpeg_masks(data):
    for tag, start, end in jpeg_segments(data):
        if tag == 0xe1 and data[start:start + 6] == b"Exif\0\0":
            yield from tiff_masks(data, start + 6, end, False)
        if tag == 0xe2 and data[start:start + 13] == b"ICC_PROFILE\0\1" and end - start >= 142:
            profile = start + 14
            yield profile + ICC_CLOCK.start, profile + ICC_CLOCK.stop, bytes(12)


def deflate_like(data, packet, normalized):
    """Change the timestamp only when zlib reproduces the original compression."""
    window = (packet[0] >> 4) + 8
    for level in (6, 1, 9, 2, 3, 4, 5, 7, 8, 0):
        def compress(payload):
            codec = zlib.compressobj(level, wbits=window)
            return codec.compress(payload) + codec.flush()

        if compress(data) == packet:
            return compress(normalized)
    return None


def png_masks(data):
    pos = 8
    while pos < len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        start, stop = pos + 8, pos + 8 + length
        changed = None
        if kind == ICCP:
            label, packet = data[start:stop].split(b"\0", 1)
            if packet[0] != 0:
                raise ValueError("Unknown iCCP compression method")
            packet = packet[1:]
            raw = zlib.decompress(packet)
            normalized = raw[:ICC_CLOCK.start] + bytes(12) + raw[ICC_CLOCK.stop:]
            compressed = deflate_like(raw, packet, normalized)
            if compressed is not None:
                changed = label + b"\0\0" + compressed
        elif kind == EXIF:
            payload = bytearray(data[start:stop])
            for a, b, replacement in tiff_masks(payload, 0, len(payload), False):
                payload[a:b] = replacement
                changed = payload
        if changed is not None:
            crc, = struct.unpack_from(">I", data, stop)
            if zlib.crc32(data[pos + 4:stop]) != crc:
                raise ValueError(f"Invalid {kind!r} CRC")
            normalized = kind + changed
            yield pos, stop + 4, (struct.pack(">I", len(changed)) + normalized
                                  + struct.pack(">I", zlib.crc32(normalized)))
        pos = stop + 4


def hashes(path):
    before = digest(path)
    with path.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
        icc = profile(stream, path.suffix)
        icc = icc[:ICC_CLOCK.start] + icc[ICC_CLOCK.stop:] if icc else None
        if path.suffix == ".jpg":
            patches = jpeg_masks(data)
            first_scan = next((start - 4 for kind, start, _ in jpeg_segments(data) if kind == 0xdb), None)
            image = hashlib.sha256(data[first_scan:]).digest() if first_scan is not None else None
        elif path.suffix == ".tif":
            patches = tiff_masks(data, 0, len(data), True)
            image = None
        else:
            patches = png_masks(data)
            image = None
        normalized = hashlib.sha256()
        cursor = 0
        with memoryview(data) as view:
            for start, end, replacement in sorted(patches):
                assert start >= cursor
                normalized.update(view[cursor:start])
                normalized.update(replacement)
                cursor = end
            normalized.update(view[cursor:])
    assert digest(path) == before, path
    return before, normalized.digest(), image, icc


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--tiff-candidate", type=Path, help="Use a separate directory for rebuilt TIFF exports")
    args = parser.parse_args()
    for mode in MODES:
        for label, (extension, _) in FORMATS.items():
            refs = sorted((args.reference / mode / label).glob(f"*.{extension}"))
            counts = Counter()
            candidate_root = args.tiff_candidate if extension == "tif" and args.tiff_candidate else args.candidate
            for reference in refs:
                candidate = candidate_root / mode / label / reference.name
                if not candidate.is_file():
                    continue
                left, right = hashes(reference), hashes(candidate)
                counts["pairs"] += 1
                counts["exact"] += left[0] == right[0]
                counts["masked"] += left[1] == right[1]
                counts["jpeg_image"] += left[2] is not None and left[2] == right[2]
                counts["icc"] += left[3] is not None and left[3] == right[3]
            pairs = counts["pairs"]
            image = f", DQT through EOI {counts['jpeg_image']}/{pairs}" if label == "jpeg" else ""
            print(f"{mode:4} {label:6} {pairs}/{len(refs)} pairs, exact {counts['exact']}/{pairs}, "
                  f"time-masked {counts['masked']}/{pairs}, ICC time-masked {counts['icc']}/{pairs}{image}", flush=True)


if __name__ == "__main__":
    main()
