"""Check Rec.2020 ICC payloads and count whole-file matches for available pairs."""

import argparse
from collections import Counter
from pathlib import Path
import hashlib
import struct
import zlib


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").digest()


def profile(stream, extension):
    if extension == ".jpg":
        assert stream.read(2) == b"\xff\xd8"
        while (marker := stream.read(2)) and marker != b"\xff\xda":
            size, = struct.unpack(">H", stream.read(2))
            data = stream.read(size - 2)
            if marker == b"\xff\xe2" and data.startswith(b"ICC_PROFILE\0\1\1"):
                return data[14:]
    elif extension == ".png":
        assert stream.read(8) == b"\x89PNG\r\n\x1a\n"
        while header := stream.read(8):
            size, kind = struct.unpack(">I4s", header)
            if kind == b"iCCP":
                return zlib.decompress(stream.read(size).split(b"\0", 1)[1][1:])
            if kind == b"IDAT":
                break
            stream.seek(size + 4, 1)
    else:
        header = stream.read(8)
        order = "<" if header.startswith(b"II") else ">"
        magic, offset = struct.unpack(order + "HI", header[2:])
        assert magic == 42
        stream.seek(offset)
        count, = struct.unpack(order + "H", stream.read(2))
        entries = stream.read(count * 12)
        for tag, _, size, offset in struct.iter_unpack(order + "HHII", entries):
            if tag == 34675:
                stream.seek(offset)
                return stream.read(size)
    return b""


def check(reference, rust_dir, expected, paired_only):
    counts = Counter()
    for path in sorted(reference.iterdir()):
        if path.suffix not in {".jpg", ".png", ".tif"}:
            continue
        export = rust_dir / reference.name / path.name if rust_dir is not None else None
        paired = export is not None and export.is_file()
        if paired_only and not paired:
            continue
        before = digest(path)
        with path.open("rb") as stream:
            actual = profile(stream, path.suffix)
        counts["oracle"] += 1
        counts["icc_exact"] += actual == expected
        counts["icc_same_time"] += actual == expected[:24] + actual[24:36] + expected[36:]
        if paired:
            counts["paired"] += 1
            counts["whole_exact"] += digest(export) == before
            with export.open("rb") as stream:
                exported = profile(stream, export.suffix)
            counts["embedded_same_time"] += exported == actual[:24] + exported[24:36] + actual[36:]
        assert digest(path) == before, path
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle", type=Path)
    parser.add_argument("rust_rec2020_icc", type=Path)
    parser.add_argument("--exports", type=Path)
    parser.add_argument("--paired-only", action="store_true")
    args = parser.parse_args()
    if args.paired_only and args.exports is None:
        parser.error("--paired-only requires --exports")
    expected = args.rust_rec2020_icc.read_bytes()
    for directory in sorted(args.oracle.iterdir()):
        if directory.is_dir():
            counts = check(directory, args.exports, expected, args.paired_only)
            print(f"{directory.name}: ICC exact {counts['icc_exact']}/{counts['oracle']}, "
                  f"same creation time {counts['icc_same_time']}/{counts['oracle']}, "
                  f"embedded ICC at same creation time {counts['embedded_same_time']}/{counts['paired']}, "
                  f"whole file {counts['whole_exact']}/{counts['paired']}", flush=True)


if __name__ == "__main__":
    main()
