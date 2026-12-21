"""Compare transupp workspaces, adjustment, marker copy and complete JPEGs."""
import hashlib
from itertools import product

from compare import DLL_SHA256, ROOT, WORK, fixture, invoke


def marker(code, payload):
    return bytes([0xff, code]) + (len(payload) + 2).to_bytes(2, "big") + payload


def main():
    tools = ROOT / "target/oracle-steps"
    assert hashlib.sha256((tools / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    folder = WORK / "transupp-steps"
    folder.mkdir(exist_ok=True)
    ref = folder / "ref.jpg"
    got = folder / "got.jpg"
    successes = rejected = 0
    for precision, (width, height, sampling), progressive in product(
        (8, 12), ((32, 48, 22), (39, 35, 21), (35, 39, 12)), (0, 1)
    ):
        fixture_path = fixture(f"transupp-steps-{precision}-{width}-{progressive}", width=width,
                               height=height, sampling=sampling, precision=precision,
                               progressive=progressive)
        data = fixture_path.read_bytes()
        input_path = folder / "input.jpg"
        input_path.write_bytes(data[:2] + marker(0xfe, b"P4-88 transupp") +
                               marker(0xe2, b"ICC_PROFILE\0\x01\x01profile") + data[2:])
        requests = [(op, perfect, trim, gray, policy, "-")
                    for op, (perfect, trim, gray), policy in product(
                        range(8), ((0, 0, 0), (0, 1, 1), (1, 0, 0)), range(5))]
        requests += [(0, 0, 0, 0, p, crop) for p, crop in
                     product(range(5), ("18x17+5+7", "40fx55+0+0", "18x17-5+3"))]
        for op, perfect, trim, grayscale, policy, crop in requests:
            args = op, perfect, trim, grayscale, policy, crop
            expected = invoke(tools / "transupp_steps.exe", input_path, ref, *args).stdout
            actual = invoke(ROOT / "target/release/examples/transupp_steps.exe", input_path, got, *args).stdout
            actual, expected = actual.splitlines(), expected.splitlines()
            assert actual == expected, (precision, width, progressive, args, actual[:5], expected[:5])
            if b"imperfect" in expected:
                rejected += 1
            else:
                assert got.read_bytes() == ref.read_bytes(), (precision, width, progressive, args)
                successes += 1
    # The JPEG 8 scale fields can change the transcode header, but the
    # unchanged coefficient grid behaves as a top-left crop on this reference.
    source = fixture("transupp-resize-probe", width=39, height=35, sampling=21)
    program = tools / "transupp_steps.exe"
    invoke(program, source, ref, 0, 0, 0, 0, 1, "-", 1, 2)
    explicit_crop = ROOT / "target/release/examples/transform.exe"
    invoke(explicit_crop, source, got, "-crop", "20x18+0+0")
    assert got.read_bytes() == ref.read_bytes()
    enlarge = invoke(program, source, ref, 0, 0, 0, 0, 1, "-", 2, 1, check=False)
    assert enlarge.returncode == 1 and b"Bogus virtual array access" in enlarge.stderr
    print("JPEG 8 coefficient resize probe: 1/2 matched a 20x18 crop; 2/1 failed with virtual array access")
    print(f"Standalone transupp: {successes} phase sequences and complete JPEGs, {rejected} imperfect requests matched")


if __name__ == "__main__":
    main()
