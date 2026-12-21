"""Generate fixtures with the shipped DLL and compare intermediate results."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "oracle"
ORACLE = WORK / "jpeg_oracle.exe"
PIXELS = ROOT / "target" / "release" / "examples" / "pixels.exe"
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






