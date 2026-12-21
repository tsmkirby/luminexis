"""Compare complete JPEG files from identical packed samples and options."""
import argparse
from itertools import product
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
        if precision == 12 and pattern == "checker":
            samples = [4095 * ((x ^ y ^ c) & 1)
                       for y in range(height) for x in range(width) for c in range(channels)]
        elif precision == 12 and pattern == "flat":
            samples = [0, 2048, 4095, 1023][:channels] * (width * height)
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


def lossy12_matrix():
    for dct, mode, (width, height), sampling in itertools.product(
            range(3), range(20, 30), ((1, 1), (17, 13), (31, 37)),
            ("111111", "221111", "411111")):
        yield dict(width=width, height=height, dct=dct, optimize=mode, sampling=sampling,
                   quality=(100 if width % 3 else 87), restart=(0, 1, -2)[height % 3],
                   smoothing=(0, 43, 100)[height % 3])
    for (source, jpeg), dct, pattern in itertools.product(
            ((1, 1), (3, 1), (3, 3), (4, 4), (4, 5), (5, 5),
             *((source, jpeg) for source in (2, *range(6, 16)) for jpeg in (1, 2, 3))),
            range(3), ("noise", "checker", "flat")):
        yield dict(input_color=source, jpeg_color=jpeg, dct=dct, pattern=pattern,
                   width=23, height=18, optimize=20, quality=100)
    for dct, scale, baseline in itertools.product(range(3), (0, 200, 5000, 20000), (0, 1)):
        yield dict(custom_scale=scale, baseline=baseline, dct=dct, optimize=23,
                   width=43, height=39, quality=91, restart=1, icc_size=17)


def sequential_matrix():
    for (source, jpeg, sampling), mode, dct in itertools.product(
            ((1, 1, "44"), (2, 2, "111111"), (2, 3, "221111"),
             (2, 3, "441111"), (4, 4, "21111121"), (4, 5, "22111122")),
            (*range(10, 16), *range(30, 36)), range(3)):
        if sampling == "441111" and mode % 20 >= 12:
            continue  # The two-component scan would contain 17 blocks per MCU.
        yield dict(input_color=source, jpeg_color=jpeg, sampling=sampling,
                   width=39, height=27, quality=98, optimize=mode, dct=dct, restart=-1)


def raw_matrix():
    for (color, sampling), mode, dct, (width, height) in itertools.product(
            ((1, "44"), (2, "111111"), (3, "221111"), (3, "322112"),
             (4, "21111121"), (5, "22111122")),
            (40, 41, 42, 44, 53, 60, 62, 64, 73), range(3), ((1, 1), (29, 33))):
        yield dict(input_color=color, jpeg_color=color, sampling=sampling,
                   width=width, height=height, quality=100, optimize=mode,
                   dct=dct, restart=-1, smoothing=83)


@lru_cache(maxsize=16)
def raw_source(width, height, sampling, precision):
    path = ENCODE / f"{width}x{height}-planes-{sampling}-{precision}.raw"
    factors = list(zip(map(int, sampling[::2]), map(int, sampling[1::2])))
    max_h, max_v = map(max, zip(*factors))
    count = sum(
        (((width * h + max_h * 8 - 1) // (max_h * 8)) * 8 + 3)
        * ((height + max_v * 8 - 1) // (max_v * 8)) * v * 8
        for h, v in factors)
    rng = random.Random(0x4A504547)
    if precision == 8:
        pixels = rng.randbytes(count)
    else:
        pixels = struct.pack(f"<{count}H", *(rng.randrange(1 << precision) for _ in range(count)))
    path.write_bytes(pixels)
    return path


def comparison(env, width=17, height=13, input_color=2, jpeg_color=3,
               quality=83, baseline=1, sampling="-", restart=0, optimize=0, dct=0,
               custom_scale=-1, icc_size=0, repeats=1, smoothing=0, pattern="noise",
               source_path=None, output_dir=ENCODE, rust=RUST, action="encode", scanlines=False, raw_imcu=False):
    precision = 12 if 20 <= optimize <= 35 or 60 <= optimize <= 75 or 100 <= optimize <= 115 else optimize // 1000 if optimize >= 1000 else 8
    raw = source_path or (
        raw_source(width, height, sampling, precision) if 40 <= optimize < 76 else
        source(width, height, CHANNELS[input_color], pattern, precision))
    options = (width, height, input_color, jpeg_color, quality, baseline, sampling,
               restart, optimize, dct, custom_scale, icc_size, repeats, smoothing)
    dll_output, rust_output = (output_dir / name for name in ("dll.jpg", "rust.jpg"))
    oracle = invoke(ORACLE, action, raw, dll_output, *options, env=env)
    rust_action = (("scanlines",) if scanlines else ("raw-imcu",) if raw_imcu else ()) + (() if action == "encode" else (action,))
    port = invoke(rust, *rust_action, raw, rust_output, *options)
    expected, actual = dll_output.read_bytes(), rust_output.read_bytes()
    if actual != expected:
        offset = next((i for i, (a, b) in enumerate(zip(actual, expected)) if a != b),
                      min(len(actual), len(expected)))
        raise AssertionError(f"{action} options={options}, pattern={pattern}: byte {offset}, "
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
    parser.add_argument("--abbreviated", action="store_true", help="run the tables-only and abbreviated image matrix")
    parser.add_argument("--raw-imcu", action="store_true", help="submit each raw input in iMCU rows")
    parser.add_argument("--raw-input", action="store_true", help="run the raw component compression matrix")
    parser.add_argument("--sequential-scans", action="store_true", help="run the sequential scan script matrix")
    parser.add_argument("--lossy12", action="store_true", help="run the 12-bit lossy matrix")
    parser.add_argument("--custom-huffman", action="store_true")
    parser.add_argument("--scanlines", action="store_true")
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
    if args.custom_huffman:
        result_dir = WORK / "custom-huffman"
        result_dir.mkdir(exist_ok=True)
        count = 0
        for precision, mode, action, (color, sampling), restart, dct in product(
            (8, 12), (0, 1, 2, 3, 10, 11, 12, 13), ("encode", "tables", "abbreviated"),
            ((1, "11"), (3, "211111"), (3, "221111")), (0, -2), (0, 1, 2),
        ):
            comparison(env, width=35, height=27, input_color=1 if color == 1 else 2,
                       jpeg_color=color, sampling=sampling, restart=restart, dct=dct,
                       optimize=80 + (20 if precision == 12 else 0) + mode, action=action,
                       output_dir=result_dir)
            count += 1
        print(f"{count} byte-identical custom Huffman JPEGs and tables streams")
        return
    if args.scanlines:
        result_dir = WORK / "encode-scanlines"
        result_dir.mkdir(exist_ok=True)
        count = 0
        dct_modes = (0, 1, 2, 4, 5, 10, 20, 21, 22, 24, 25, 30)
        for mode, action, (input_color, jpeg_color), restart, icc_size in product(
            (*dct_modes, 8100, 12701, 16701), ("encode", "abbreviated"),
            ((1, 1), (2, 2)), (0, -3), (0, 12, 65520),
        ):
            if action == "abbreviated" and mode >= 1000:
                continue
            comparison(env, width=15, height=19, input_color=input_color, jpeg_color=jpeg_color,
                       optimize=mode, action=action, restart=restart, icc_size=icc_size,
                       output_dir=result_dir, scanlines=True)
            count += 1
        print(f"{count} byte-identical scanline encodes")
        return
    cases = matrix()
    if args.abbreviated:
        cases = (
            dict(action=action, optimize=mode + precision, input_color=layout[0],
                 jpeg_color=layout[1], width=35, height=23, restart=-2,
                 custom_scale=scale, quality=17 if scale >= 0 else 83,
                 baseline=int(scale != 250), icc_size=73)
            for action, precision, layout, scale, mode in itertools.product(
                ("tables", "abbreviated"), (0, 20), ((1, 1), (2, 2), (2, 3), (4, 4), (4, 5)),
                (-1, 25, 250), (0, 1, 2, 3, 4, 5, 7, 10, 11, 14),
            )
        )
    elif args.raw_input or args.raw_imcu:
        cases = raw_matrix()
    elif args.sequential_scans:
        cases = sequential_matrix()
    elif args.lossy12:
        cases = lossy12_matrix()
    for case in cases:
        comparison(env, raw_imcu=args.raw_imcu, **case)
        count += 1
    print(f"{count} byte-identical encoder cases")


if __name__ == "__main__":
    main()
