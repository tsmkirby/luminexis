"""Compare buffered output when the current Huffman scan is still arriving."""
import argparse
import hashlib
from itertools import product
import re
import struct

from compare import DLL_SHA256, ORACLE, PIXELS, WORK, fixture, invoke

ENTROPY_END = re.compile(rb"\xff+([^\x00\xff\xd0-\xd7])")


def scans(data):
    offset = 2
    while data[offset:offset + 2] != b"\xff\xd9":
        assert data[offset] == 255, offset
        marker = data[offset + 1]
        size = int.from_bytes(data[offset + 2:offset + 4], "big")
        offset += 2 + size
        if marker == 0xDA:
            end = ENTROPY_END.search(data, offset).start()
            yield offset, end
            offset = end


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    expected, actual = (WORK / name for name in ("partial.dll", "partial.rust"))
    cases = ((8, 22, 1, 3), (12, 22, 1, 0)) if args.smoke else product(
        (8, 12), (11, 12, 21, 22), (0, 1), (0, 3)
    )
    total = partial = empty = 0
    for precision, sampling, progressive, restart in cases:
        path = fixture(f"partial-{precision}-{sampling}-{progressive}-{restart}",
                       width=51, height=87, precision=precision, sampling=sampling,
                       quality=79, progressive=progressive, restart=restart)
        specs = ((0, 1, 2), (1, 0, 2)) if args.smoke else (
            (0, 1, 2), (0, 0, 2), (1, 1, 8), (2, 1, 1)
        )
        for scan, (start, end) in enumerate(scans(path.read_bytes()), 1):
            prefixes = sorted({start + (end - start) * percent // 100
                               for percent in (0, 12, 36, 63, 87, 97)})
            for prefix, smooth, (dct, fancy, color) in product(prefixes, (0, 1), specs):
                scale = (8, 3, 13)[dct]
                signed_scan = -scan if smooth else scan
                flag = "prefix-smooth" if smooth else "prefix"
                invoke(ORACLE, "buffered-prefix", path, expected, dct, fancy, scale, 8,
                       color, -1, signed_scan, prefix)
                invoke(PIXELS, path, actual, fancy, color, 1, dct,
                       scale, 8, precision, flag, scan, prefix)
                reference = expected.read_bytes()
                output = actual.read_bytes()
                _, rows, _, _ = struct.unpack_from("<4H", reference)
                got_rows = struct.unpack_from("<H", output, 2)[0] if output else 0
                if (rows and reference != output) or (not rows and output):
                    first = next((i for i, (a, b) in enumerate(zip(output, reference)) if a != b),
                                 min(len(output), len(reference)))
                    raise AssertionError(
                        f"{path.name} scan {scan}, input {prefix} ({start}..{end}), "
                        f"{smooth=}, {dct=}, {fancy=}, {color=}: DLL {rows} rows, "
                        f"Rust {got_rows} rows, first difference at byte {first}"
                    )
                total += 1
                empty += rows == 0
                partial += 0 < rows < (87 * scale + 7) // 8
    assert partial > 0 and empty > 0
    print(f"In-progress scan parity: {total} cases, {partial} partial rasters, {empty} suspensions before output")


if __name__ == "__main__":
    main()

