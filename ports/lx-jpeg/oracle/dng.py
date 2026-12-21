"""Compare the RawSpeed lossy DNG dispatch with the archive oracle."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import sys

from compare import PIXELS, WORK, fixture, invoke

RAWSPEED = Path(__file__).resolve().parents[2] / "lx-rawspeed"
sys.path.insert(0, str(RAWSPEED / "oracle"))
from compare_dng import opcode, pack, write_dng

ARCHIVE = RAWSPEED / "target" / "p485" / "archive_dump.exe"
COMPARE = RAWSPEED / "target" / "release" / "examples" / "compare_image.exe"


def rust_tile(path, output):
    invoke(PIXELS, path, output, 1, -1, 1, 0)
    pixels = output.read_bytes()
    width, height, precision, cpp = struct.unpack_from("<4H", pixels)
    if precision != 8 or len(pixels) != 8 + width * height * cpp:
        raise RuntimeError(f"unexpected Rust tile layout for {path.name}")
    return width, height, cpp, pixels[8:]


def expected_pixels(width, height, cpp, tiles, tile_size):
    tile_width, tile_height = tile_size
    across = (width + tile_width - 1) // tile_width
    stride = width * cpp * 2
    result = bytearray(stride * height)
    for index, (jw, jh, jc, pixels) in enumerate(tiles):
        assert jc == cpp
        x = index % across * tile_width
        y = index // across * tile_height
        row_size = min(width - x, jw) * cpp
        for row in range(min(height - y, jh)):
            destination = (y + row) * stride + x * cpp * 2
            source = row * jw * cpp
            result[destination:destination + row_size * 2:2] = pixels[source:source + row_size]
    return result


def compression_tags(data):
    """Read compression from the primary TIFF IFD chain and SubIFDs."""
    order = {b"II": "<", b"MM": ">"}[data[:2]]
    magic, root = struct.unpack_from(order + "HI", data, 2)
    if magic != 42:
        raise ValueError("expected classic TIFF")
    pending = [root]
    visited = {0}
    found = set()
    while pending:
        offset = pending.pop()
        if offset in visited:
            continue
        visited.add(offset)
        count, = struct.unpack_from(order + "H", data, offset)
        for i in range(count):
            entry = offset + 2 + i * 12
            tag, kind, length = struct.unpack_from(order + "HHI", data, entry)
            if tag == 259 and kind == 3 and length == 1:
                found.add(struct.unpack_from(order + "H", data, entry + 8)[0])
            elif tag == 330 and kind in (4, 13) and length:
                sub, = struct.unpack_from(order + "I", data, entry + 8)
                if length == 1:
                    pending.append(sub)
                else:
                    pending.extend(struct.unpack_from(order + f"{length}I", data, sub))
        pending.append(struct.unpack_from(order + "I", data, offset + 2 + 12 * count)[0])
    return found


def inventory(manifest):
    records = json.loads(manifest.read_text(encoding="utf-8"))
    lossy = []
    for record in records:
        path = manifest.parent / record["file"]
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        if digest != record["sha256"]:
            raise RuntimeError(f"SHA-256 mismatch: {path}")
        if 0x884C in compression_tags(data):
            lossy.append(path.name)
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise RuntimeError(f"RAW changed during inventory: {path}")
    print(f"Corpus DNGs with compression 0x884c: {len(lossy)}/{len(records)}")
    for name in lossy:
        print(name)


def check_archive(wrapped, dumped, env):
    baseline = None
    for threads in (1, 8):
        threaded = dict(env, OMP_NUM_THREADS=str(threads))
        invoke(ARCHIVE, RAWSPEED / "data" / "cameras.xml", wrapped, dumped, env=threaded)
        reference = dumped.read_bytes()
        if baseline is not None and reference != baseline:
            raise AssertionError(f"Archive differs at 1/8 workers: {wrapped.name}")
        baseline = reference
        invoke(COMPARE, wrapped, dumped, dumped.with_suffix(".rust"), env=threaded)
    return baseline


def check_corpus(roots, env):
    files = sorted({path.resolve() for root in roots for path in root.rglob("*")
                    if path.is_file() and path.suffix.lower() == ".dng"})
    if not files:
        raise RuntimeError("No corpus DNG files found")
    lossy = 0
    for path in files:
        with path.open("rb") as stream:
            before = hashlib.file_digest(stream, "sha256").hexdigest()
        try:
            if 0x884C in compression_tags(path.read_bytes()):
                dumped = WORK / "corpus-dng.archive"
                reference = check_archive(path, dumped, env)
                header, _, _ = reference.partition(b"\n\n")
                if b"\nstatus=ok\n" not in header:
                    raise AssertionError(f"Lossy corpus DNG was rejected: {path}")
                print(f"Exact archive parity at 1/8 workers: {path}", flush=True)
                lossy += 1
        finally:
            with path.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != before:
                    raise RuntimeError(f"RAW changed during inventory: {path}")
    print(f"Corpus DNGs with compression 0x884c: {lossy}/{len(files)}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, help="inventory local corpus DNGs")
    parser.add_argument("--corpus", nargs="+", type=Path, help="check lossy DNGs under these directories")
    args = parser.parse_args()
    if args.manifest:
        inventory(args.manifest)
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join((
        r"C:\Dev\LUMINEXIS\luminexis\runtime\darktable\bin",
        r"C:\msys64\ucrt64\bin", env.get("PATH", ""),
    ))
    if args.corpus:
        check_corpus(args.corpus, env)
    count = 0
    for sampling in (11, 21, 22):
        for progressive, arithmetic in ((0, 0), (1, 0), (0, 1), (1, 1)):
            name = f"dng-{sampling}-{progressive}-{arithmetic}"
            tile = fixture(name, width=23, height=17, sampling=sampling, restart=2,
                           progressive=progressive, arithmetic=arithmetic)
            pixels = rust_tile(tile, WORK / "dng-rust.pixels")
            for width, height, tiled in ((23, 17, False), (41, 29, True)):
                wrapped = WORK / f"{name}-{width}.dng"
                dumped = WORK / f"{name}-{width}.archive"
                copies = 4 if tiled else 1
                write_dng(wrapped, bps=8, format_=1, cpp=3, size=(width, height),
                          blocks=[tile.read_bytes()] * copies,
                          tile=(23, 17) if tiled else None, compression=0x884c)
                header, _, actual = check_archive(wrapped, dumped, env).partition(b"\n\n")
                if b"status=ok\n" not in header:
                    raise RuntimeError(f"archive could not decode {wrapped.name}: {header!r}")
                expected = expected_pixels(width, height, 3, [pixels] * copies, (23, 17))
                if expected != actual:
                    raise AssertionError(f"Does not match archive pixels: {wrapped.name}")
                count += 1
    print(f"RawSpeed archive parity through the lossy DNG decoder at 1/8 workers: {count} cases")

    width, height = 23, 17
    tile = fixture("dng-list2-tile", width=width, height=height, sampling=22)
    region = pack("8I", 0, 0, height, width, 0, 3, 1, 1)
    deltas = pack("I", height) + pack(f"{height}f", *[0.0125 * (y % 5 - 2) for y in range(height)])
    list2 = pack("I", 1) + opcode(10, region + deltas)
    wrapped = WORK / "dng-list2.dng"
    dumped = WORK / "dng-list2.archive"
    write_dng(wrapped, bps=8, format_=1, cpp=3, size=(width, height),
              blocks=[tile.read_bytes()], compression=0x884c,
              extra={51009: (7, list2)})
    header, _, _ = check_archive(wrapped, dumped, env).partition(b"\n\n")
    if b"\nstatus=ok\n" not in header:
        raise AssertionError("Archive rejected the OpcodeList2 fixture")
    print("RawSpeed lossy DNG OpcodeList2 parity at 1/8 workers: 1 case")


if __name__ == "__main__":
    main()

