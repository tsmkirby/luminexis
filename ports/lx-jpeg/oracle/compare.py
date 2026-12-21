"""Generate fixtures with the shipped DLL and compare intermediate results."""
import argparse
import hashlib
import os
import struct
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "oracle"
ORACLE = WORK / "jpeg_oracle.exe"
PIXELS = ROOT / "target" / "release" / "examples" / "pixels.exe"
RAW = ROOT / "target" / "release" / "examples" / "raw.exe"
RUST = ROOT / "target" / "release" / "examples" / "coefficients.exe"
DLL_SHA256 = "22286acc18b907d03eec1177c99f54a802a6f8437888d1abb79e65a7ecd14605"


def invoke(exe, *args, env=None, check=True):
    result = subprocess.run(
        [str(exe), *map(str, args)], capture_output=True, env=env, timeout=90
    )
    if check and (result.returncode or result.stderr):
        raise RuntimeError(f"{exe.name} {args}: {result.returncode}, {result.stderr!r}")
    return result


def fixture(name, *, width=39, height=27, input_color=2, jpeg_color=-1,
            precision=8, predictor=0, point=0, quality=83, sampling=0,
            restart=0, progressive=0, arithmetic=0, optimize=0, dct=0):
    path = WORK / f"{name}.jpg"
    invoke(ORACLE, "gen", path, width, height, input_color, jpeg_color, precision,
           predictor, point, quality, sampling, restart, progressive, arithmetic,
           optimize, dct)
    return path


def coefficient_fixtures():
    for precision in (8, 12):
        for progressive in (0, 1):
            for restart in (0, 1, 3):
                for sampling in (11, 21, 22, 41):
                    yield fixture(f"arith-{precision}-{progressive}-{restart}-{sampling}",
                                  precision=precision, progressive=progressive,
                                  restart=restart, sampling=sampling, arithmetic=1)
    for progressive in (0, 1):
        for sampling in (11, 12, 13, 14, 21, 22, 24, 31, 41, 42):
            for restart in (0, 3):
                yield fixture(f"huff-{progressive}-{sampling}-{restart}",
                              sampling=sampling, progressive=progressive, restart=restart)
        for sampling in (11, 21, 22, 41):
            yield fixture(f"huff12-{progressive}-{sampling}", sampling=sampling,
                          precision=12, progressive=progressive, restart=2, optimize=1)
        for color, jpeg_color in ((1, 1), (2, 2), (4, 4), (4, 5)):
            yield fixture(f"color-{progressive}-{color}-{jpeg_color}", input_color=color,
                          jpeg_color=jpeg_color, progressive=progressive, optimize=1)
    for width, height in ((1, 1), (3, 7), (8, 8), (9, 8), (8, 9), (256, 193)):
        yield fixture(f"edge-{width}x{height}", width=width, height=height, quality=100,
                      sampling=22, progressive=1, restart=1)


def compare(fixture_path, rust_output, oracle_output):
    expected = oracle_output.read_bytes()
    actual = rust_output.read_bytes()
    if expected != actual:
        offset = next((i for i, (a, b) in enumerate(zip(expected, actual)) if a != b),
                      min(len(actual), len(expected)))
        raise AssertionError(f"{fixture_path.name}: first difference at byte {offset}, "
                             f"oracle {len(expected)} bytes, Rust {len(actual)} bytes")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("extra", nargs="*", type=Path, help="additional Huffman DCT JPEGs")
    parser.add_argument("--pixels", action="store_true")
    parser.add_argument("--lossless", action="store_true")
    parser.add_argument("--scaling", action="store_true")
    parser.add_argument("--rgb565", action="store_true")
    parser.add_argument("--one-pass", action="store_true")
    parser.add_argument("--two-pass", action="store_true")
    parser.add_argument("--external-palette", action="store_true")
    parser.add_argument("--scanlines", action="store_true")
    parser.add_argument("--buffered", action="store_true")
    parser.add_argument("--raw", action="store_true")
    parser.add_argument("--unknown", action="store_true")
    parser.add_argument("--dct", nargs="+", choices=(0, 1, 2), type=int, default=(0, 1, 2))
    args = parser.parse_args()
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    count = 0
    oracle_output = WORK / "oracle.coefficients"
    rust_output = WORK / "rust.coefficients"
    paths = (*coefficient_fixtures(), *args.extra)
    for path in paths:
        invoke(ORACLE, "coeff", path, oracle_output)
        invoke(RUST, path, rust_output)
        compare(path, rust_output, oracle_output)
        count += 1
    print(f"Coefficient parity: {count} files")
    if args.pixels:
        pixel_checks(paths, args.dct)
    if args.rgb565:
        rgb565_checks(args.dct)
    if args.one_pass:
        quantization_checks(two_pass=False)
    if args.two_pass:
        quantization_checks(two_pass=True)
    if args.external_palette:
        external_palette_checks()
    if args.scanlines:
        scanline_checks()
        two_pass_scanline_checks()
    if args.buffered:
        buffered_checks()
    if args.raw:
        raw_checks(args.dct)
    if args.unknown:
        unknown_color_checks()
    if args.lossless:
        lossless_checks()
    if args.scaling:
        scaling_checks()
        precision_checks()


def pixel_checks(paths, methods):
    rust_output = WORK / "rust.pixels"
    oracle_output = WORK / "oracle.pixels"
    base_env = {key: value for key, value in os.environ.items()
                if not key.upper().startswith("JSIMD_FORCE")}
    modes = {"default": base_env, "sse2": dict(base_env, JSIMD_FORCESSE2="1"),
             "scalar": dict(base_env, JSIMD_FORCENONE="1")}
    for mode, env in modes.items():
        checked = 0
        for path in paths:
            for dct in methods:
                for fancy in (0, 1):
                    colors = (-1, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15) if dct == 0 else (-1,)
                    for color in colors:
                        result = invoke(ORACLE, "pixels", path, oracle_output,
                                        dct, fancy, 1, 1, color, env=env, check=False)
                        # Explicit color conversion requests can be invalid for a
                        # given JPEG color space.
                        if (result.returncode == 1 and color != -1
                                and b"Unsupported color conversion request" in result.stderr):
                            continue
                        if result.returncode or result.stderr:
                            raise RuntimeError(f"{path.name} {mode} {dct=} {fancy=} {color=}: "
                                               f"{result.returncode}, {result.stderr!r}")
                        invoke(PIXELS, path, rust_output, fancy, color, int(mode != "scalar"), dct)
                        try:
                            compare(path, rust_output, oracle_output)
                        except AssertionError as e:
                            raise AssertionError(f"{mode} {dct=} {fancy=} {color=}: {e}") from e
                        checked += 1
        print(f"Pixel parity ({mode}): {checked} cases")


def rgb565_checks(methods):
    oracle_output = WORK / "oracle.rgb565"
    rust_output = WORK / "rust.rgb565"
    base_env = {key: value for key, value in os.environ.items()
                if not key.upper().startswith("JSIMD_FORCE")}
    fixtures = []
    for precision in (8, 12):
        for color, encoded, sampling in ((1, 1, 0), (2, 2, 0), (2, 3, 11),
                                         (2, 3, 12), (2, 3, 21), (2, 3, 22),
                                         (2, 3, 41)):
            for width, height in ((3, 5), (39, 27)):
                path = fixture(f"rgb565-{precision}-{encoded}-{sampling}-{width}",
                               input_color=color, jpeg_color=encoded, sampling=sampling,
                               width=width, height=height, precision=precision, quality=97)
                fixtures.append((path, precision, precision))
                if precision == 8:
                    fixtures.append((path, 8, 12))
    for mode, override in (("default", {}), ("sse2", {"JSIMD_FORCESSE2": "1"}),
                           ("scalar", {"JSIMD_FORCENONE": "1"})):
        checked = 0
        for path, precision, output_precision in fixtures:
            oracle_cmd = "pixels12" if precision != output_precision else "pixels"
            for dct in methods:
                for fancy in (0, 1):
                    for scale in (3, 8, 11):
                        for dither in (0, 1, 2):
                            invoke(ORACLE, oracle_cmd, path, oracle_output, dct, fancy,
                                   scale, 8, 16, dither, env=dict(base_env, **override))
                            invoke(PIXELS, path, rust_output, fancy, 16, int(mode != "scalar"),
                                   dct, scale, 8, output_precision, dither)
                            try:
                                compare(path, rust_output, oracle_output)
                            except AssertionError as e:
                                raise AssertionError(
                                    f"{mode} {dct=} {fancy=} {scale=} {output_precision=} "
                                    f"{dither=}: {e}") from e
                            checked += 1
        print(f"RGB565 parity ({mode}): {checked} cases")


def quantization_checks(two_pass):
    mode = "two-pass" if two_pass else "one-pass"
    oracle_output = WORK / f"oracle.{mode}"
    rust_output = WORK / f"rust.{mode}"
    count = 0
    for precision in (8, 12):
        layouts = ((1, 1, 0, (1, 2, 6, 8)), (2, 2, 0, (1, 2, 6, 12)),
                   (2, 3, 22, (1, 2, 3, 6, 7, 8, 10, 13, 14, 15)),
                   (4, 4, 0, (4,)), (4, 5, 0, (4, 5)))
        for input_color, encoded, sampling, outputs in layouts:
            path = fixture(f"quantize-{precision}-{encoded}", width=37, height=29,
                           precision=precision, input_color=input_color,
                           jpeg_color=encoded, sampling=sampling, quality=95)
            for color in outputs:
                for fancy in (0, 1):
                    for dither in (0, 1, 2):
                        for desired in (16, 31, 256 if precision == 8 else 1021):
                            if two_pass:
                                desired = -desired
                            invoke(ORACLE, "pixels", path, oracle_output, 0, fancy, 1, 1,
                                   color, dither, desired)
                            invoke(PIXELS, path, rust_output, fancy, color, 1, 0, 1, 1,
                                   precision, dither, desired)
                            try:
                                compare(path, rust_output, oracle_output)
                            except AssertionError as e:
                                raise AssertionError(f"{color=} {fancy=} {dither=} {desired=}: {e}") from e
                            count += 1
    print(f"Palette and index parity ({mode}): {count} cases")


def external_palette_checks():
    oracle_output = WORK / "oracle.external"
    rust_output = WORK / "rust.external"
    count = 0
    for precision in (8, 12):
        path = fixture(f"palette-{precision}", precision=precision, sampling=22, quality=95)
        for color in (2, 6, 8):
            for fancy in (0, 1):
                for dither in (0, 1, 2):
                    for colors in (1, 17, 256 if precision == 8 else 1021):
                        invoke(ORACLE, "pixels", path, oracle_output, 0, fancy, 1, 1,
                               color, dither, colors, "external")
                        invoke(PIXELS, path, rust_output, fancy, color, 1, 0, 1, 1,
                               precision, dither, colors, "external")
                        compare(path, rust_output, oracle_output)
                        count += 1
    print(f"External palette and index parity: {count} cases")


def scanline_checks():
    ref = WORK / "oracle.region"
    got = WORK / "rust.region"
    count = 0
    for precision in (8, 12):
        for sampling, progressive, arithmetic in ((0, 0, 0), (11, 1, 1), (12, 0, 0),
                                                    (21, 0, 1), (22, 1, 0), (41, 0, 0)):
            color = 2 if sampling else 1
            path = fixture(f"region-{precision}-{sampling}", width=73, height=49,
                           input_color=color, precision=precision, sampling=sampling,
                           progressive=progressive, arithmetic=arithmetic)
            for fancy in (0, 1):
                for scale in (3, 8, 11):
                    for region in ((0, 1, 0, 7), (0, 3, 3, 15), (5, 8, 1, 12),
                                   (19, 8, 17, 9), (7, 9, 53, 7)):
                        for out_color, dither, palette in ((2, 0, ()), (16, 2, ()),
                                                          (2, 1, (31,)), (2, 2, (31,))):
                            invoke(ORACLE, "region", path, ref, 0, fancy, scale, 8, out_color,
                                   dither, *region, *palette)
                            invoke(PIXELS, path, got, fancy, out_color, 1, 0, scale, 8,
                                   precision, dither, *palette, "region", *region)
                            try:
                                compare(path, got, ref)
                            except AssertionError as e:
                                raise AssertionError(f"{fancy=} {scale=} {region=} "
                                                     f"{out_color=} {dither=} {palette=}: {e}") from e
                            count += 1
    print(f"Cropped and skipped scanline parity: {count} cases")


def two_pass_scanline_checks():
    ref = WORK / "oracle.two-pass-region"
    got = WORK / "rust.two-pass-region"
    count = 0
    for precision in (8, 12):
        for sampling, progressive, arithmetic in ((0, 0, 0), (11, 1, 1), (21, 0, 1), (22, 1, 0)):
            path = fixture(f"region-{precision}-{sampling}", width=73, height=49,
                           input_color=2 if sampling else 1, precision=precision,
                           sampling=sampling, progressive=progressive, arithmetic=arithmetic)
            for out_color in ((1, 2) if sampling == 0 else (1, 2, 3, 8, 13)):
                for fancy in (0, 1):
                    for scale in (3, 8, 11):
                        full_width = (73 * scale + 7) // 8
                        for x, width in ((0, full_width), (0, 3), (19, 8)):
                            for dither in (0, 1, 2):
                                region = (x, width, "-", 100)
                                invoke(ORACLE, "region", path, ref, 0, fancy, scale, 8,
                                       out_color, dither, *region, -31)
                                invoke(PIXELS, path, got, fancy, out_color, 1, 0, scale, 8,
                                       precision, dither, -31, "region", *region)
                                try:
                                    compare(path, got, ref)
                                except AssertionError as e:
                                    raise AssertionError(
                                        f"{out_color=} {fancy=} {scale=} {region=} {dither=}: {e}"
                                    ) from e
                                count += 1

            for out_color in (1, 2):
                region = (0, 73, 1, 100)
                oracle = invoke(ORACLE, "region", path, ref, 0, 1, 8, 8, out_color, 2,
                                *region, -31, check=False)
                rust = invoke(PIXELS, path, got, 1, out_color, 1, 0, 8, 8, precision, 2,
                              -31, "region", *region, check=False)
                assert oracle.returncode and b"error 48 Requested features are incompatible" in oracle.stderr, oracle
                assert rust.returncode and b"UnsupportedScanlineOperation" in rust.stderr, rust
    print(f"Two-pass scanline palette and index parity: {count} cases, plus 16 skip errors")


def buffered_checks():
    ref = WORK / "oracle.buffered"
    suspended = WORK / "oracle.buffered-stream"
    got = WORK / "rust.buffered"
    count = 0
    suspended_count = 0
    for precision in (8, 12):
        for sampling, arithmetic in ((11, 0), (21, 1), (22, 0), (41, 1)):
            path = fixture(f"buffered-{precision}-{sampling}-{arithmetic}",
                           width=41, height=35, precision=precision, sampling=sampling,
                           progressive=1, arithmetic=arithmetic, restart=3)
            for scale in (3, 8, 11):
                for scan in range(1, 12):
                    for smooth in (False, True):
                        signed_scan = -scan if smooth else scan
                        invoke(ORACLE, "buffered", path, ref, 0, 1, scale, 8, 2, 0, signed_scan)
                        if not arithmetic:
                            invoke(ORACLE, "buffered-stream", path, suspended, 0, 1, scale, 8,
                                   2, 0, signed_scan)
                            compare(path, suspended, ref)
                            suspended_count += 1
                        for mode in ("smooth" if smooth else "scan",
                                     "stream-smooth" if smooth else "stream"):
                            invoke(PIXELS, path, got, 1, 2, 1, 0, scale, 8, precision, 0,
                                   mode, scan)
                            try:
                                compare(path, got, ref)
                            except AssertionError as e:
                                raise AssertionError(f"{mode=} {scale=} {scan=} {smooth=}: {e}") from e
                        count += 1
    print(f"Buffered scan parity: {count} Rust slice and {count} Rust single-byte chunk cases")
    print(f"Suspending DLL source parity: {suspended_count} cases")


def raw_checks(methods):
    ref = WORK / "oracle.raw"
    got = WORK / "rust.raw"
    count = 0
    for precision in (8, 12):
        for sampling in (0, 11, 12, 21, 22, 23, 31, 41):
            path = fixture(f"raw-{precision}-{sampling}", width=41, height=35, precision=precision,
                           input_color=2 if sampling else 1, sampling=sampling, progressive=1)
            outputs = (8, 12) if precision == 8 else (12,)
            for output_precision in outputs:
                mode = "raw12" if output_precision != precision else "raw"
                for dct in methods:
                    for scale in (1, 3, 7, 8, 11, 16):
                        invoke(ORACLE, mode, path, ref, dct, scale, 8)
                        invoke(RAW, path, got, dct, scale, 8, output_precision, 1)
                        try:
                            compare(path, got, ref)
                        except AssertionError as e:
                            raise AssertionError(f"{output_precision=} {dct=} {scale=}: {e}") from e
                        count += 1
    print(f"Raw component parity: {count} cases")


def unknown_color_checks():
    def segment(marker, payload):
        return bytes((255, marker)) + struct.pack(">H", len(payload) + 2) + payload

    ref = WORK / "oracle.unknown"
    got = WORK / "rust.unknown"
    count = 0
    for precision in (8, 12):
        for components in (2, 5, 10):
            frame = bytes((precision, 0, 1, 0, 1, components))
            frame += b"".join(bytes((i + 1, 0x11, 0)) for i in range(components))
            data = b"\xff\xd8" + segment(0xDB, bytes((0,)) + bytes((8,)) * 64)
            data += segment(0xC1, frame)
            counts = bytes((1,)) + bytes(15)
            data += segment(0xC4, bytes((0,)) + counts + bytes((4,)) +
                            bytes((16,)) + counts + bytes((0,)))
            # The ABI limits scan selectors to the first four frame components.
            for i in range(min(4, components)):
                data += segment(0xDA, bytes((1, i + 1, 0, 0, 63, 0)))
                data += bytes(((i << 3) | 3,))
            path = WORK / f"unknown-{precision}-{components}.jpg"
            path.write_bytes(data + b"\xff\xd9")
            for out_color in (-1, 0):
                for scale in (3, 8, 16):
                    invoke(ORACLE, "pixels", path, ref, 0, 1, scale, 8, out_color)
                    invoke(PIXELS, path, got, 1, out_color, 1, 0, scale, 8, precision)
                    compare(path, got, ref)
                    count += 1
            if components > 4:
                bad = path.with_suffix(".selector.jpg")
                bad.write_bytes(data + segment(0xDA, bytes((1, 5, 0, 0, 63, 0))) +
                                b"\x23\xff\xd9")
                actual = invoke(ORACLE, "pixels", bad, ref, 0, 1, 1, 1, 0, check=False)
                expected = invoke(PIXELS, bad, got, 1, 0, 1, 0, check=False)
                assert actual.returncode == expected.returncode == 1
                assert b"Invalid component ID 5 in SOS" in actual.stderr
                assert b"InvalidComponentId { id: 5 }" in expected.stderr
    print(f"Unknown color space passthrough parity: {count} cases")


def scaling_checks():
    count = 0
    ref = WORK / "scale-oracle.pixels"
    got = WORK / "scale-rust.pixels"
    for precision in (8, 12):
        for sampling in (11, 12, 21, 22, 41, 42):
            path = fixture(f"scale-{precision}-{sampling}", precision=precision,
                           sampling=sampling, progressive=1, restart=2)
            for fancy in (0, 1):
                for numerator in range(1, 17):
                    invoke(ORACLE, "pixels", path, ref, 0, fancy, numerator, 8, -1)
                    invoke(PIXELS, path, got, fancy, -1, 1, 0, numerator, 8)
                    try:
                        compare(path, got, ref)
                    except AssertionError as error:
                        raise AssertionError(f"{numerator=} {fancy=}: {error}") from error
                    count += 1
    print(f"Scaling pixel parity: {count} cases")


def precision_checks():
    count = 0
    ref = WORK / "precision-oracle.pixels"
    got = WORK / "precision-rust.pixels"
    for sampling in (11, 21, 22):
        path = fixture(f"precision-8-to-12-{sampling}", sampling=sampling, progressive=1)
        for dct in (0, 1, 2):
            for scale in (1, 2, 4, 8, 16):
                invoke(ORACLE, "pixels12", path, ref, dct, 1, scale, 8, -1)
                invoke(PIXELS, path, got, 1, -1, 1, dct, scale, 8, 12)
                try:
                    compare(path, got, ref)
                except AssertionError as error:
                    raise AssertionError(f"{dct=} {scale=}: {error}") from error
                count += 1
    print(f"8-to-12-bit sample parity: {count} cases")


def lossless_checks():
    count = 0
    ref = WORK / "lossless-oracle.pixels"
    got = WORK / "lossless-rust.pixels"
    for precision in (2, 7, 8, 9, 12, 13, 16):
        for predictor in range(1, 8):
            for input_color in (1, 2, 4):
                width = 19
                path = fixture(f"lossless-{precision}-{predictor}-{input_color}",
                               width=width, height=9, input_color=input_color,
                               jpeg_color=input_color, precision=precision,
                               predictor=predictor, point=min(precision - 1, predictor % 3),
                               restart=width * 3)
                invoke(ORACLE, "pixels", path, ref, 0, 1, 1, 1, -1)
                invoke(PIXELS, path, got, 1, -1, 1, 0)
                compare(path, got, ref)
                count += 1
    print(f"Lossless pixel parity: {count} cases")


if __name__ == "__main__":
    main()






