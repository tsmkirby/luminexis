"""Compare the largest complete DCT JPEG preview found in each corpus RAW."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re

from compare import WORK, ORACLE, PIXELS, compare, invoke

SOI = b"\xff\xd8\xff"
SCAN_END = re.compile(rb"\xff+(?=[^\x00\xff\xd0-\xd7])")
DCT = (0xC0, 0xC1, 0xC2)


def jpeg_end(data, start):
    """Follow marker lengths and entropy stuffing to the first real EOI."""
    pos = start + 2
    has_frame = has_scan = False
    while pos + 1 < len(data) and data[pos] == 0xFF:
        while pos < len(data) and data[pos] == 0xFF:
            pos += 1
        if pos == len(data):
            break
        marker = data[pos]
        pos += 1
        if marker == 0xD9:
            return pos if has_frame and has_scan else None
        if marker in (0xD8, 0) or pos + 2 > len(data):
            break
        length = int.from_bytes(data[pos:pos + 2], "big")
        if length < 2 or pos + length > len(data):
            break
        pos += length
        if marker in DCT:
            has_frame = True
        if marker == 0xDA:
            has_scan = True
            ending = SCAN_END.search(data, pos)
            if not ending:
                break
            pos = ending.start()
    return None


def biggest_preview(data):
    best = (0, 0)
    start = data.find(SOI)
    while start != -1:
        end = jpeg_end(data, start)
        if end is not None and end - start > best[1] - best[0]:
            best = (start, end)
        start = data.find(SOI, start + len(SOI))
    return best


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("corpus", type=Path)
    args = parser.parse_args()
    oracle_output = WORK / "corpus-oracle.pixels"
    rust_output = WORK / "corpus-rust.pixels"
    env = {key: value for key, value in os.environ.items()
           if not key.upper().startswith("JSIMD_FORCE")}
    counts = Counter()
    for manifest in sorted(args.corpus.glob("*/manifest.json")):
        for index, record in enumerate(json.loads(manifest.read_text(encoding="utf-8"))):
            original = manifest.parent / record["file"]
            data = original.read_bytes()
            digest = hashlib.sha256(data).hexdigest()
            if digest != record["sha256"]:
                raise RuntimeError(f"SHA-256 mismatch: {original}")
            start, end = biggest_preview(data)
            try:
                if start == end:
                    print(f"No complete preview: {original.name}")
                    counts["no_preview"] += 1
                    continue
                path = WORK / f"preview-{manifest.parent.name}-{index}.jpg"
                path.write_bytes(data[start:end])
                counts["extracted"] += 1
                for dct in (0, 1, 2):
                    try:
                        invoke(ORACLE, "pixels", path, oracle_output, dct, 1, 1, 1, -1, env=env)
                        invoke(PIXELS, path, rust_output, 1, -1, 1, dct)
                        compare(path, rust_output, oracle_output)
                    except (AssertionError, RuntimeError) as error:
                        counts["failed"] += 1
                        print(f"{original.name} {dct=}: {error}")
                    else:
                        counts["matched"] += 1
            finally:
                with original.open("rb") as stream:
                    if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                        raise RuntimeError(f"RAW changed during comparison: {original}")
    print(dict(counts))
    if counts["failed"] or not counts["matched"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
