"""Compare coefficient compression with copied critical parameters."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ORACLE, ROOT, WORK, compare, fixture, invoke


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    output = WORK / "write-coefficients"
    output.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/write_coefficients.exe"
    count = 0
    colors = ((1, 1, 11), (2, 2, 11), (2, 3, 11), (2, 3, 22),
              (2, 3, 41), (4, 4, 11), (4, 5, 21))
    for (source, stored, sampling), precision, source_progressive in product(colors, (8, 12), (0, 1)):
        path = fixture(f"write-coefficients-{stored}-{sampling}-{precision}-{source_progressive}",
                       input_color=source, jpeg_color=stored, sampling=sampling,
                       precision=precision, progressive=source_progressive)
        for (optimize, arithmetic, progressive), restart, edit in product(
                ((0, 0, 0), (1, 0, 0), (0, 0, 1), (0, 1, 0), (0, 1, 1)), (0, 2), (0, 1)):
            expected, actual = output / "dll.jpg", output / "rust.jpg"
            settings = optimize, arithmetic, restart, progressive, edit
            invoke(ORACLE, "write-coefficients", path, expected, *settings)
            invoke(rust, path, actual, *settings)
            compare(path, actual, expected)
            count += 1
    print(f"Coefficient writes matched: {count}")


if __name__ == "__main__":
    main()
