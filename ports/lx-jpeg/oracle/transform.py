"""Compare complete Rust transform outputs with the pinned DLL jpegtran."""
import argparse
import hashlib
from itertools import product
import struct

from compare import DLL_SHA256, ROOT, WORK, compare, fixture, invoke

RUST = ROOT / "target" / "release" / "examples" / "transform.exe"
JPEGTRAN = WORK / "jpegtran_oracle.exe"
OUTPUT = WORK / "transform"
OPERATIONS = (
    (), ("-flip", "horizontal"), ("-flip", "vertical"),
    ("-transpose",), ("-transverse",),
    ("-rotate", "90"), ("-rotate", "180"), ("-rotate", "270"),
)
CODING = (
    (), ("-optimize",), ("-progressive",), ("-arithmetic",),
    ("-arithmetic", "-progressive"),
    ("-optimize", "-restart", "2"), ("-arithmetic", "-restart", "1B"),
)


def marker(code, payload):
    return bytes((255, code)) + struct.pack(">H", len(payload) + 2) + payload


def exif(order):
    signature = b"II" if order == "<" else b"MM"
    return (b"Exif\0\0" + signature + struct.pack(order + "HIH", 42, 8, 1)
            + struct.pack(order + "HHII", 0x8769, 4, 1, 26) + bytes(4)
            + struct.pack(order + "H", 2)
            + struct.pack(order + "HHII", 0xA002, 3, 1, 49)
            + struct.pack(order + "HHII", 0xA003, 3, 1, 35) + bytes(4))


def metadata_fixtures(path):
    data = path.read_bytes()
    app2 = marker(0xE2, b"ICC_PROFILE\0\x01\x01test") + marker(0xE2, b"Other APP2")
    comments = marker(0xFE, b"before scans")
    jfif = marker(0xE0, b"JFIF\0\x01\x02\x01\0\x48\0\x60\0\0")
    extra = marker(0xE0, b"JFXX\0unregistered") + marker(0xEF, b"APP15")
    trailer = marker(0xFE, b"after scans") + b"\xff\xd9"
    for name, prefix in (
        ("exif-le", marker(0xE1, exif("<")) + jfif + extra + app2 + comments),
        ("exif-be", marker(0xE1, exif(">")) + jfif + extra + comments + app2),
        ("jfif-first", jfif + marker(0xE1, exif("<")) + app2 + extra + comments),
        ("com-first", comments + marker(0xE1, exif("<")) + jfif + extra + app2),
        ("jfif-unknown-version", marker(0xE0, b"JFIF\0\x02\x08\x02\0\x14\0\x30\0\0") + comments),
    ):
        dest = OUTPUT / (name + ".jpg")
        # Replace the original JFIF header so density and version are observable.
        end = 4 + int.from_bytes(data[4:6], "big") if data[2:4] == b"\xff\xe0" else 2
        dest.write_bytes(data[:2] + prefix + data[end:-2] + trailer)
        yield dest


def compare_case(path, switches, rejection=None, warning=False):
    expected = OUTPUT / "expected.jpg"
    actual = OUTPUT / "actual.jpg"
    ref = invoke(JPEGTRAN, *switches, "-outfile", expected, path, check=False)
    rust = invoke(RUST, path, actual, *switches, check=False)
    if rejection:
        message, kind = rejection
        if ref.returncode != 1 or message not in ref.stderr or (
            rust.returncode != 1 or rust.stderr.strip() != kind
        ):
            raise AssertionError(f"{path.name} {switches}: reference {ref}, Rust {rust}")
        return
    if ref.returncode != (2 if warning else 0) or rust.returncode or rust.stderr:
        raise AssertionError(f"{path.name} {switches}: reference {ref}, Rust {rust}")
    try:
        compare(path, actual, expected)
    except AssertionError as error:
        raise AssertionError(f"{error}, switches {switches}") from error


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--regions", action="store_true")
    parser.add_argument("--drop", action="store_true")
    parser.add_argument("--previews", action="store_true", help="use the RAW previews staged by corpus.py")
    args = parser.parse_args()
    assert hashlib.sha256((WORK / "libjpeg-8.dll").read_bytes()).hexdigest() == DLL_SHA256
    OUTPUT.mkdir(exist_ok=True)
    if args.previews:
        previews = sorted(WORK.glob("preview-*.jpg"))
        if not previews:
            raise RuntimeError("run corpus.py to extract the staged RAW previews")
        switches = (
            ("-rotate", "90", "-trim", "-optimize", "-copy", "all"),
            ("-transverse", "-progressive"),
            ("-arithmetic", "-restart", "2", "-copy", "none"),
        )
        for path, options in product(previews, switches):
            compare_case(path, options)
        print(f"Transform parity: {len(previews) * len(switches)} JPEGs from {len(previews)} RAW previews")
        return
    imperfect = b"transformation is not perfect", b"ImperfectTransform"
    invalid_crop = b"Invalid crop request", b"InvalidCrop"
    conversion = b"Unsupported color conversion request", b"UnsupportedColorConversion"
    count = rejected = 0

    def check(path, switches, rejection=None, warning=False):
        nonlocal count, rejected
        compare_case(path, switches, rejection, warning)
        if rejection:
            rejected += 1
        else:
            count += 1

    if args.drop:
        for precision, sampling, quality in product((8, 12), (11, 12, 21, 22, 41), (65, 83)):
            canvas = fixture(f"drop-canvas-{precision}-{sampling}-{quality}", precision=precision,
                             sampling=sampling, width=97, height=71, quality=quality,
                             progressive=1, restart=3)
            for insert_quality, offset, grayscale, trim in product(
                (quality, 91), ("+0+0", "+3+7", "-0-0", "-7-3"), (False, True), (False, True)
            ):
                insert_sampling = 11 if grayscale else sampling
                # A gray insertion still needs the same luma ratio as the canvas.
                insert = fixture(f"drop-insert-{precision}-{insert_sampling}-{insert_quality}-{grayscale}",
                                 precision=precision, width=47, height=39, sampling=insert_sampling,
                                 quality=insert_quality, input_color=1 if grayscale else 2,
                                 progressive=int(trim), arithmetic=int(trim))
                check(canvas, ("-drop", offset, insert) + (("-trim",) if trim else ())
                      + CODING[count % len(CODING)])
            check(canvas, ("-drop", "+51+0", insert), invalid_crop)
        insert = fixture("drop-mismatch-insert", width=47, height=39, sampling=11)
        canvas = fixture("drop-mismatch-canvas", width=97, height=71, sampling=22)
        check(canvas, ("-drop", "+0+0", insert),
              (b"sampling ratio", b"MismatchedDropSampling { component: 1, vertical: false, canvas: [1, 2], insert: [1, 1] }"))
        print(f"Drop parity: {count} byte-identical JPEGs, {rejected} matching rejections")
        return

    if args.regions:
        for i, (precision, sampling, (width, height)) in enumerate(product(
            (8, 12), (11, 12, 21, 22, 41), ((65, 51), (96, 64))
        )):
            path = fixture(f"regions-{precision}-{sampling}-{width}x{height}",
                           precision=precision, sampling=sampling, width=width, height=height,
                           progressive=i % 2, arithmetic=(i // 2) % 2, restart=3)
            for j, (geometry, trim, grayscale) in enumerate(product(
                ("+0+0", "+1+7", "+17+17", "-9-7", f"+{width - 1}+{height - 1}"),
                ((), ("-trim",)), ((), ("-grayscale",))
            )):
                check(path, ("-roll", geometry) + trim + grayscale + CODING[(i + j) % len(CODING)])
            for j, (geometry, grayscale) in enumerate(product(
                ("17x13+5+7", "17fx13-5-7", "17rx13+5+7", "17r+0+0", "17r-0+0",
                 f"{width - 8}r-0+0", f"{width - 8}r+0+0", "+0+0", "+17-17",
                 f"1x1+{width - 1}+{height - 1}"),
                ((), ("-grayscale",))
            )):
                check(path, ("-wipe", geometry) + grayscale + CODING[(i + j) % len(CODING)])
            if width % (sampling // 10 * 8):
                check(path, ("-roll", "+1+0", "-perfect"), imperfect)
            check(path, ("-roll", f"+{width}+0"), invalid_crop)
            check(path, ("-wipe", "0x10"), invalid_crop)
        print(f"Region transform parity: {count} byte-identical JPEGs, {rejected} matching rejections")
        return

    crops = (
        (), ("-crop", "25x19+5+3"), ("-crop", "25fx19f-5-3"),
        ("-crop", "+17+17"), ("-crop", "17x17-1-1"),
    )
    fixtures = list(product((8, 12), (11, 12, 21, 22, 31, 41), ((49, 35), (96, 64))))
    if args.smoke:
        fixtures = [(8, 22, (49, 35)), (12, 21, (96, 64))]
    for i, (precision, sampling, (width, height)) in enumerate(fixtures):
        path = fixture(f"transform-{precision}-{sampling}-{width}x{height}", precision=precision,
                       sampling=sampling, width=width, height=height, quality=91,
                       progressive=i % 2, arithmetic=(i // 2) % 2, restart=3)
        for j, (operation, crop, trim) in enumerate(product(OPERATIONS, crops, ((), ("-trim",)))):
            coding = CODING[(i + j) % len(CODING)]
            check(path, operation + crop + trim + coding)
        for operation in OPERATIONS:
            h, v = divmod(sampling, 10)
            required = {
                ("-flip", "horizontal"): (True, False), ("-flip", "vertical"): (False, True),
                ("-rotate", "90"): (False, True), ("-rotate", "270"): (True, False),
                ("-rotate", "180"): (True, True), ("-transverse",): (True, True),
            }.get(operation, (False, False))
            fails = (required[0] and width % (h * 8) or required[1] and height % (v * 8))
            check(path, operation + ("-perfect", "-trim"), imperfect if fails else None)
        for operation in OPERATIONS:
            check(path, operation + ("-grayscale", "-crop", "17x17-1-1", "-progressive"))

    for (input_color, jpeg_color), operation in product(
        ((1, 1), (2, 2), (4, 4), (4, 5)), OPERATIONS
    ):
        path = fixture(f"transform-color-{jpeg_color}", input_color=input_color,
                       jpeg_color=jpeg_color, width=41, height=29, sampling=11)
        for coding in CODING:
            check(path, operation + coding + ("-copy", "all"))
        check(path, operation + ("-grayscale",), None if jpeg_color == 1 else conversion)

    extension = fixture("transform-extension", width=49, height=35, sampling=22, progressive=1)
    for crop, trim in product(
        ("96x72+16+16", "64x72-1-18", "97fx19+5+3", "190rx19-55-3",
         "23x70+2+16", "80rx90+16+16", "165rx49-50-4", "51fx36+0+0"),
        ((), ("-trim",)),
    ):
        check(extension, ("-crop", crop) + trim)
    check(extension, ("-crop", "64x72", "-perfect"), imperfect)
    for crop in ("0x10", "10x10+45+0", "+50+0", "64x35+17+0", "48x34-2-0"):
        check(extension, ("-crop", crop), invalid_crop)
    check(extension, ("-rotate", "90", "-crop", "64x64"), invalid_crop)

    missing_quant = OUTPUT / "missing-quantization.jpg"
    counts = bytes((1,)) + bytes(15)
    missing_quant.write_bytes(
        b"\xff\xd8" + marker(0xDB, bytes((0,)) + bytes((8,)) * 64)
        + marker(0xC0, bytes((8, 0, 1, 0, 1, 2, 1, 0x11, 0, 2, 0x11, 255)))
        + marker(0xC4, bytes((0,)) + counts + bytes((0,))
                 + bytes((0x10,)) + counts + bytes((0,)))
        + marker(0xDA, bytes((1, 1, 0, 0, 63, 0))) + b"\x3f\xff\xd9"
    )
    check(missing_quant, (), (b"Quantization table 0xff was not defined",
                              b"MissingQuantizationTable { index: 255 }"))

    profile = OUTPUT / "replacement.icc"
    profile.write_bytes(bytes(range(256)) * 260)
    for metadata in metadata_fixtures(extension):
        for copy_mode, operation, replacement in product(
            ("none", "comments", "all", "icc"),
            ((), ("-rotate", "90"), ("-crop", "25x19-5-3"), ("-grayscale",)),
            ((), ("-icc", profile)),
        ):
            check(metadata, ("-copy", copy_mode) + operation + replacement,
                  warning="unknown-version" in metadata.name)
    print(f"Transform parity: {count} byte-identical JPEGs, {rejected} matching rejections")


if __name__ == "__main__":
    main()

