"""Compare partial table emission and reuse across aborted image sessions."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ORACLE, ROOT, WORK, compare, invoke


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    output = WORK / "table-state"
    output.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/table_state.exe"
    for precision, mode in product((8, 12), (0, 1, 2)):
        expected, actual = output / "dll.bin", output / "rust.bin"
        invoke(ORACLE, "table-state", expected, precision, mode)
        invoke(rust, actual, precision, mode)
        compare(output / f"{precision}-{mode}", actual, expected)
    print("Table-state sequences matched: 6 (12 table streams, 12 JPEGs, 12 rasters)")


if __name__ == "__main__":
    main()
