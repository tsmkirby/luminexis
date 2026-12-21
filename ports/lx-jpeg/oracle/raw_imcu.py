"""Compare each raw output iMCU, including the padding of visible blocks."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ORACLE, ROOT, WORK, compare, fixture, invoke


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    output = WORK / "raw-imcu"
    output.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/raw_imcu.exe"
    count = 0
    for (width, height), sampling, precision, progressive in product(
            ((1, 1), (19, 17), (33, 32)), (11, 21, 22, 41), (8, 12), (0, 1)):
        path = fixture(f"imcu-{width}-{height}-{sampling}-{precision}-{progressive}",
                       width=width, height=height, sampling=sampling, precision=precision,
                       progressive=progressive, restart=2)
        for num, denom, dct in ((1, 1, 0), (1, 1, 1), (1, 1, 2), (1, 2, 0), (13, 8, 0)):
            mode = "raw-imcu12" if precision == 12 else "raw-imcu"
            expected, actual = output / "dll.bin", output / "rust.bin"
            invoke(ORACLE, mode, path, expected, dct, num, denom)
            invoke(rust, path, actual, dct, num, denom, precision, 1)
            compare(path, actual, expected)
            count += 1
    print(f"Raw iMCU output matches: {count}")


if __name__ == "__main__":
    main()
