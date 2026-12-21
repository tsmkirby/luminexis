"""Compare complete JPEG files from identical packed samples and options."""
import argparse
from functools import lru_cache
import hashlib
import itertools
import os
import random
import struct

from compare import DLL_SHA256, ORACLE, ROOT, WORK, invoke

RUST = ROOT / "target" / "release" / "examples" / "encode.exe"
ENCODE = WORK / "encode"
CHANNELS = (0, 1, 3, 3, 4, 4, 3, 4, 3, 4, 4, 4, 4, 4, 4, 4)


@lru_cache(maxsize=16)
def source(width, height, channels, pattern, precision):
    path = ENCODE / f"{width}x{height}-{channels}-{pattern}-{precision}.raw"
    count = width * height * channels
    if precision != 8:
        rng = random.Random(0x4A504547)
        samples = [rng.randrange(1 << precision) for _ in range(count)]
        if precision == 16:
            samples[:2] = [0, 32768][:count]
        pixels = bytes(samples) if precision < 8 else struct.pack(f"<{count}H", *samples)
    elif pattern == "noise":
        pixels = random.Random(0x4A504547).randbytes(count)
    elif pattern == "flat":
        pixels = bytes([0, 128, 255, 33][channel % 4]
                       for channel in range(channels)) * (width * height)
    elif pattern == "checker":
        pixels = bytes(255 * ((x ^ y ^ c) & 1)
                       for y in range(height) for x in range(width) for c in range(channels))
    else:
        pixels = bytes((x * 19 + y * 13 + c * 71) % 256
                       for y in range(height) for x in range(width) for c in range(channels))
    path.write_bytes(pixels)
    return path


def valid_sampling(components):
    factors = list(itertools.product(range(1, 5), repeat=2))
    for sampling in itertools.product(factors, repeat=components):
        h, v = map(max, zip(*sampling))
        if components > 1 and sum(x * y for x, y in sampling) > 10:
            continue
        if all(h % x == 0 and v % y == 0 for x, y in sampling):
            yield "".join(f"{x}{y}" for x, y in sampling)


def matrix():
    sizes = [(1, 1), (1, 19), (21, 1), (8, 8), (9, 9), (15, 17), (32, 24), (37, 35)]
    for quality, baseline, dct in itertools.product(range(1, 101), (0, 1), range(3)):
        w, h = sizes[quality % len(sizes)]
        yield dict(width=w, height=h, quality=quality, baseline=baseline, dct=dct,
                   optimize=quality % 2, restart=(0, 1, -2)[quality % 3])
    samplings = ("111111", "211111", "221111", "121111", "411111", "141111",
                 "311111", "131111", "421111", "241111", "221211", "222211")
    for sampling, (w, h), dct in itertools.product(samplings, sizes, range(3)):
        yield dict(sampling=sampling, width=w, height=h, dct=dct, quality=100,
                   pattern=("noise", "gradient", "checker", "flat")[(w + h) % 4])
    for sampling, dct, smoothing in itertools.product(samplings, range(3), (1, 50, 100)):
        yield dict(sampling=sampling, dct=dct, smoothing=smoothing, width=19, height=11, quality=96)
    for components, color, input_color in ((1, 1, 1), (3, 3, 2), (4, 5, 4)):
        for i, sampling in enumerate(valid_sampling(components)):
            yield dict(sampling=sampling, width=23, height=25, jpeg_color=color,
                       input_color=input_color, dct=i % 3, optimize=i % 2, smoothing=(0, 79)[i % 2])
    for dct, mode, sampling in itertools.product(range(3), (0, 1, 2, 5), ("111111", "221111")):
        yield dict(width=251, height=283, quality=100, dct=dct, optimize=mode,
                   restart=-3, sampling=sampling)
    for input_color, dct, jpeg in itertools.product((2, *range(6, 16)), range(3), (1, 2, 3)):
        yield dict(input_color=input_color, jpeg_color=jpeg, width=39, height=25,
                   dct=dct, quality=100, optimize=1, restart=-2)
    for input_color, jpeg in ((1, 1), (3, 1), (3, 3), (4, 4), (4, 5), (5, 5)):
        for dct, optimize, quality in itertools.product(range(3), (0, 1), (1, 75, 100)):
            yield dict(input_color=input_color, jpeg_color=jpeg, dct=dct, optimize=optimize,
                       quality=quality, width=17, height=29, restart=3)
    for scale, dct, baseline in itertools.product((0, 1, 25, 100, 200, 5000, 20000), range(3), (0, 1)):
        yield dict(custom_scale=scale, baseline=baseline, dct=dct, width=43, height=39,
                   quality=95, optimize=1, restart=1)
    for mode, dct, restart, (w, h) in itertools.product((2, 3), range(3), (0, 1, -2), sizes):
        yield dict(width=w, height=h, dct=dct, optimize=mode, restart=restart,
                   quality=(81 if w % 2 else 100))
    for (input_color, jpeg), mode, (w, h) in itertools.product(
            ((1, 1), (4, 4), (4, 5), (2, 2), (2, 3)), (2, 3), ((1, 1), (25, 19), (83, 77))):
        yield dict(width=w, height=h, dct=1, optimize=mode, restart=-2,
                   input_color=input_color, jpeg_color=jpeg, quality=100)
    # Large images exercise the EOB run and refinement correction buffer limits.
    for mode, pattern in itertools.product((2, 3), ("flat", "noise")):
        yield dict(width=1577, height=1393, pattern=pattern, optimize=mode, quality=95)
    for mode, dct, restart, (w, h) in itertools.product(range(4, 10), range(3), (0, 1, -2), sizes):
        yield dict(width=w, height=h, dct=dct, optimize=mode, restart=restart,
                   quality=(79 if w % 2 else 100))
    for (input_color, jpeg), mode in itertools.product(
            ((1, 1), (4, 4), (4, 5), (2, 2), (2, 3)), range(4, 10)):
        yield dict(width=73, height=51, dct=2, optimize=mode, restart=-2,
                   input_color=input_color, jpeg_color=jpeg, quality=100)
    for precision, predictor, (input_color, jpeg), restart in itertools.product(
            (2, 7, 8, 9, 12, 13, 16), range(1, 8), ((1, 1), (2, 2), (3, 3), (4, 4), (5, 5)), (0, -2)):
        point = (predictor - 1) % precision
        yield dict(width=17, height=9, restart=restart, input_color=input_color,
                   jpeg_color=jpeg, optimize=precision * 1000 + predictor * 100 + point)
    for icc_size, jpeg in itertools.product((1, 65519, 65520, 144102), (1, 2, 3)):
        yield dict(icc_size=icc_size, jpeg_color=jpeg, width=18, height=27, optimize=1)


def comparison(env, width=17, height=13, input_color=2, jpeg_color=3,
               quality=83, baseline=1, sampling="-", restart=0, optimize=0, dct=0,
               custom_scale=-1, icc_size=0, repeats=1, smoothing=0, pattern="noise",
               source_path=None, output_dir=ENCODE, rust=RUST):
    precision = optimize // 1000 if optimize >= 1000 else 8
    raw = source_path or source(width, height, CHANNELS[input_color], pattern, precision)
    options = (width, height, input_color, jpeg_color, quality, baseline, sampling,
               restart, optimize, dct, custom_scale, icc_size, repeats, smoothing)
    dll_output, rust_output = (output_dir / name for name in ("dll.jpg", "rust.jpg"))
    oracle = invoke(ORACLE, "encode", raw, dll_output, *options, env=env)
    port = invoke(rust, raw, rust_output, *options)
    expected, actual = dll_output.read_bytes(), rust_output.read_bytes()
    if actual != expected:
        offset = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                      min(len(actual), len(expected)))
        raise AssertionError(f"options={options}, pattern={pattern}: byte {offset}, "
                             f"DLL {expected[offset:offset+12].hex()} ({len(expected)} bytes), "
                             f"Rust {actual[offset:offset+12].hex()} ({len(actual)} bytes)")
    if repeats > 1:
        if rust == RUST:
            print("DLL", oracle.stdout.decode().strip(), "| Rust", port.stdout.decode().strip())
        else:
            print("DLL", oracle.stdout.decode().strip())
            print("Rust", port.stdout.decode().strip())


def compare_previews(env):
    previews = sorted(WORK.glob("preview-*.jpg"))
    if not previews:
        raise RuntimeError("run corpus.py to extract the staged RAW previews")
    output_dir = ENCODE / "previews"
    output_dir.mkdir(exist_ok=True)
    decoded = output_dir / "decoded.pixels"
    raw = output_dir / "source.raw"
    count = 0
    for preview in previews:
        invoke(ORACLE, "pixels", preview, decoded, 0, 1, 1, 1, 2, env=env)
        data = decoded.read_bytes()
        width, height, precision, channels = struct.unpack_from("<4H", data)
        if (precision, channels, len(data) - 8) != (8, 3, width * height * 3):
            raise RuntimeError(f"unexpected RGB preview layout: {preview.name}")
        raw.write_bytes(memoryview(data)[8:])
        for quality, mode, sampling in ((85, 0, "-"), (95, 1, "111111"), (95, 2, "-")):
            comparison(env, width=width, height=height, quality=quality, optimize=mode,
                       sampling=sampling, source_path=raw, output_dir=output_dir,
                       pattern=preview.name)
            count += 1
    print(f"{count} byte-identical encodes from {len(previews)} decoded RAW previews")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bench", type=int, default=0, metavar="REPEATS")
    parser.add_argument("--dll-sse2", action="store_true", help="force the SSE2 DLL dispatch")
    parser.add_argument("--previews", action="store_true", help="encode the RAW previews staged by corpus.py")
    parser.add_argument("--stage-profile", action="store_true", help="time stages in the DLL and Rust benchmark builds")
    args = parser.parse_args()
    if args.stage_profile and args.bench < 2:
        parser.error("--stage-profile requires --bench with at least two repeats")
    if hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() != DLL_SHA256:
        raise RuntimeError("unexpected oracle DLL")
    ENCODE.mkdir(exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("JSIMD_")}
    env.pop("LX_JPEG_PROFILE", None)
    if args.dll_sse2:
        env["JSIMD_FORCESSE2"] = "1"
    if args.previews:
        compare_previews(env)
        return
    if args.bench:
        rust = RUST
        output_dir = ENCODE
        if args.stage_profile:
            env["LX_JPEG_PROFILE"] = "1"
            rust = ROOT / "target" / "stage-profile" / "release" / "examples" / "encode.exe"
            output_dir = ENCODE / "stage-profile"
            output_dir.mkdir(exist_ok=True)
        comparison(env, width=1537, height=1025, quality=85, repeats=args.bench,
                   rust=rust, output_dir=output_dir)
        return
    count = 0
    for case in matrix():
        comparison(env, **case)
        count += 1
    print(f"{count} byte-identical encoder cases")


if __name__ == "__main__":
    main()
