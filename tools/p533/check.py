"""Build the pinned GreyCard oracle and compare every CPU output bit."""

import argparse
import hashlib
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[2]
DEFAULT = [2, 1, 13, 310, 120, 1, 130, 120, 1]


def run(*args):
    subprocess.run([str(a) for a in args], cwd=ROOT, check=True, timeout=600)


def digest(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def fixture(path, w, h, kind):
    with path.open("wb") as f:
        f.write(struct.pack("<II", w, h))
        for y in range(h):
            for x in range(w):
                level = 0.05 if x < w // 2 else 0.72
                rgb = [level] * 3
                if x == w // 2 - 1:
                    rgb = [0.32, 0.08, 0.52]
                if x == w // 2:
                    rgb = [0.51, 0.89, 0.53]
                if kind == "signed":
                    rgb = [channel + (((x + 4) * (y + 17) * (i + 1)) % 79 - 39) / 170
                           for i, channel in enumerate(rgb)]
                if kind == "flat":
                    rgb = [0.125] * 3
                f.write(struct.pack("<fff", *rgb))


def review_png(before, after, output):
    def rows(path):
        data = path.read_bytes()
        w, h = struct.unpack_from("<II", data)
        pixels = struct.iter_unpack("<fff", data[8:])
        rgb = bytearray()
        for r, g, b in pixels:
            linear = (1.66049*r - 0.58764*g - 0.07285*b,
                      -0.12455*r + 1.13290*g - 0.00835*b,
                      -0.01815*r - 0.10058*g + 1.11873*b)
            for c in linear:
                c = min(max(c, 0.0), 1.0)
                rgb.append(round((12.92*c if c < 0.0031308 else 1.055*c**(1/2.4)-0.055)*255))
        return w, h, rgb

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    w, h, a = rows(before)
    _, _, b = rows(after)
    stride = w * 3
    scan = b"".join(b"\0" + a[i:i+stride] + b"\xff" * 12 + b[i:i+stride]
                    for i in range(0, len(a), stride))
    output.write_bytes(b"\x89PNG\r\n\x1a\n"
                       + chunk(b"IHDR", struct.pack(">IIBBBBB", 2*w+4, h, 8, 2, 0, 0, 0))
                       + chunk(b"IDAT", zlib.compress(scan))
                       + chunk(b"IEND", b""))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--greycard", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--crop", action="append", nargs=5, default=[],
                        metavar=("RAW", "X", "Y", "W", "H"))
    args = parser.parse_args()
    target = args.work.resolve() / "target"
    target.mkdir(parents=True, exist_ok=True)
    os.environ["CARGO_TARGET_DIR"] = str(target)
    os.environ["CARGO_BUILD_JOBS"] = "4"
    with tempfile.TemporaryDirectory(dir=target, prefix="defringe-oracle-") as scratch:
        scratch = Path(scratch)
        (scratch / "src").mkdir()
        shutil.copyfile(Path(__file__).with_name("greycard_oracle.rs"), scratch / "src/main.rs")
        core = (args.greycard / "crates/greycard-core").resolve().as_posix()
        manifest = scratch / "Cargo.toml"
        manifest.write_text(f'''[package]
name = "p533-greycard-oracle"
version = "0.1.0"
edition = "2024"

[dependencies]
greycard-core = {{ path = "{core}" }}
rayon = "1"

[patch.crates-io]
rawler = {{ git = "https://github.com/jessolmstead/dnglab", rev = "c335f0ce1c758c7677ac439aa3f491aebf66577f" }}
''')
        run("cargo", "build", "--offline", "--release", "--manifest-path", manifest)
        run("cargo", "build", "--offline", "--release", "--manifest-path", "luminexis/Cargo.toml",
            "-p", "lx-gc-defringe", "--example", "oracle_compare")
        oracle = target / "release/p533-greycard-oracle.exe"
        compare = target / "release/examples/oracle_compare.exe"
        baseline = scratch / "input.f32"
        output = scratch / "output.f32"
        cases = [
            (0, 0, "edge", DEFAULT),
            (10, 10, "edge", DEFAULT),
            (67, 63, "flat", DEFAULT),
            (289, 239, "edge", DEFAULT),
            (289, 239, "edge", [2, 1, 13, 310, 120, 0, 130, 120, 0]),
            (289, 239, "edge", [2, 1, 3, 310, 360, 0.37, 130, 120, 0]),
            (333, 229, "signed", [4.7, 1, 9, 355, 88, 0.8, 120, 201, 0.62]),
            (333, 229, "signed", [1.3, 2, 32, -20, 280, 0.4, 10, 320, 0.7]),
            (1280, 800, "edge", DEFAULT),
        ]
        count = 0

        def check(options):
            nonlocal count
            hashes = []
            for workers in (1, 8):
                run(oracle, "run", baseline, output, workers, *options)
                run(compare, baseline, output, workers, *options)
                hashes.append(digest(output))
                count += 1
            assert hashes[0] == hashes[1], hashes
            print("Exact output SHA-256", hashes[0], flush=True)

        for w, h, kind, options in cases:
            fixture(baseline, w, h, kind)
            check(options)
        for index, (raw, *roi) in enumerate(args.crop, 1):
            raw = Path(raw).resolve()
            original = digest(raw)
            try:
                run(oracle, "crop", raw, baseline, *roi)
                check(DEFAULT)
                if not math.prod(map(int, roi[2:])):
                    continue
                review = args.work / "review"
                review.mkdir(exist_ok=True)
                review_png(baseline, output, review / f"{index:02}-{raw.stem}-before-after-100.png")
            finally:
                assert digest(raw) == original, f"Corpus file changed: {raw}"
                print("Unchanged RAW SHA-256", original, raw.name, flush=True)
        print(f"{count} exact image comparisons at 1 and 8 workers", flush=True)


if __name__ == "__main__":
    main()
