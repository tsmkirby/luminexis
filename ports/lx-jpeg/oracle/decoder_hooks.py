"""Compare custom marker processors, save limits, and restart recovery."""
import hashlib
from itertools import product
import re

from compare import DLL_SHA256, ORACLE, ROOT, WORK, compare, fixture, invoke


def segment(code, payload):
    return bytes((255, code)) + (len(payload) + 2).to_bytes(2, "big") + payload


def main():
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    output = WORK / "decoder-hooks"
    output.mkdir(exist_ok=True)
    rust = ROOT / "target/release/examples/decoder_hooks.exe"
    count = 0
    for precision, progressive, stored in product((8, 12), (0, 1), (2, 3)):
        path = fixture(f"hooks-{precision}-{progressive}-{stored}", width=35, height=27,
                       precision=precision, progressive=progressive, jpeg_color=stored, restart=1)
        data = path.read_bytes()
        middle = (segment(0xe1, b"first") + segment(0xe2, b"12345") +
                  segment(0xfe, b"first comment") + segment(0xe2, b"x") + segment(0xe1, b""))
        tail = segment(0xfe, b"last comment") + segment(0xe1, bytes(range(128)))
        data = data[:2] + middle + data[2:-2] + tail + data[-2:]
        rst = next(re.finditer(rb"\xff\xd0", data)).start() + 1
        for marker, action, replace_adobe in product((0xd0, 0xd1, 0xd6), (0, 1, 2, 3), (0, 1)):
            variant = output / "input.jpg"
            variant.write_bytes(data[:rst] + bytes((marker,)) + data[rst + 1:])
            expected, actual = output / "dll.bin", output / "rust.bin"
            invoke(ORACLE, "decoder-hooks", variant, expected, action, replace_adobe)
            invoke(rust, variant, actual, action, replace_adobe)
            compare(path, actual, expected)
            count += 1
    print(f"Decoder marker and restart hook cases matched: {count}")


if __name__ == "__main__":
    main()
