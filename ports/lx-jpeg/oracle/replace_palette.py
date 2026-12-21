"""Compare three colormaps installed on one buffered decoder."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ORACLE, ROOT, WORK, compare, fixture, invoke


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    output = WORK / "replace-palette"
    output.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/replace_palette.exe"
    count = 0
    for precision, sampling, progressive in product((8, 12), (11, 21, 22, 41), (0, 1)):
        path = fixture(f"replace-palette-{precision}-{sampling}-{progressive}",
                       precision=precision, sampling=sampling, progressive=progressive)
        for dither in (0, 1, 2):
            expected, actual = output / "dll.bin", output / "rust.bin"
            invoke(ORACLE, "replace-palette", path, expected, dither)
            invoke(rust, path, actual, dither)
            compare(path, actual, expected)
            count += 3
    print(f"Buffered palette passes matched: {count}")


if __name__ == "__main__":
    main()
