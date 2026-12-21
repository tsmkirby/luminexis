"""Compare standalone compressor, core and full decoder geometry."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ORACLE, ROOT, WORK, fixture, invoke


def compare(*args):
    expected = invoke(ORACLE, "dimensions", *args).stdout.split()
    actual = invoke(ROOT / "target/release/examples/dimensions.exe", *args).stdout.split()
    assert expected == actual, (args, expected, actual)


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    count = 0
    for (width, height), lossless in product(((0, 0), (1, 9), (65500, 65501),
                                              (2**32 - 1, 2**32 - 2)), (0, 1)):
        compare("compress", width, height, lossless)
        count += 1

    configurations = [
        {"sampling": sampling, "precision": precision}
        for sampling, precision in product((11, 12, 21, 22, 24, 31, 41, 42), (8, 12))
    ] + [
        {"input_color": 1, "jpeg_color": 1},
        {"input_color": 2, "jpeg_color": 2},
        {"input_color": 4, "jpeg_color": 4},
        {"input_color": 4, "jpeg_color": 5},
        {"input_color": 1, "jpeg_color": 1, "predictor": 2, "precision": 16},
        {"input_color": 2, "jpeg_color": 2, "predictor": 2, "precision": 12},
    ]
    ratios = [(i, 8) for i in range(1, 17)] + [(0, 0), (1, 0), (17, 13),
                                               (2**29, 7), (2**32 - 1, 2**31)]
    for i, config in enumerate(configurations):
        path = fixture(f"dimensions-{i}", **config)
        for num, denom in ratios:
            compare("core", path, num, denom)
            compare("full", path, num, denom, -1, 0, 0)
            count += 2
        for color, fancy, quantized in product((-1, 0, 1, 2, 3, 4, 5, 7, 11, 16), (0, 1), (0, 1)):
            compare("full", path, 1, 1, color, fancy, quantized)
            count += 1
    print(f"Standalone geometry matches: {count}")


if __name__ == "__main__":
    main()
