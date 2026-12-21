"""Measure diagnostic coverage on deterministic damaged JPEG inputs."""
from collections import Counter
import random
import re

from compare import ORACLE, PIXELS, WORK, fixture, invoke


def cases():
    data = fixture("diagnostics-source", width=41, height=33, sampling=22, restart=3).read_bytes()
    scan = data.index(b"\xff\xda")
    entropy = scan + 2 + int.from_bytes(data[scan + 2:scan + 4], "big")
    yield "empty", b""
    yield "non-jpeg", b"JPEG"
    yield "missing-eoi", data[:-2]
    yield "truncated-entropy", data[:(len(data) + entropy) // 2]
    yield "truncated-dht", data[:data.index(b"\xff\xc4") + 8]
    restart = data.index(b"\xff\xd0", entropy)
    yield "out-of-order-rst", data[:restart + 1] + b"\xd6" + data[restart + 2:]
    yield "junk-before-marker", data[:2] + b"padding" + data[2:]
    rng = random.Random(488)
    for n in range(64):
        damaged = bytearray(data)
        offset = rng.randrange(entropy, len(data) - 2)
        damaged[offset] ^= 1 << rng.randrange(8)
        yield f"entropy-flip-{n}", damaged


def marker_cases():
    data = fixture("diagnostics-source", width=41, height=33, sampling=22, restart=3).read_bytes()
    frame = data.index(b"\xff\xc0")
    frame_end = frame + 2 + int.from_bytes(data[frame + 2:frame + 4], "big")
    scan = data.index(b"\xff\xda")
    quant = data.index(b"\xff\xdb")
    huffman = data.index(b"\xff\xc4")
    restart = data.index(b"\xff\xdd")

    def change(offset, replacement):
        return data[:offset] + replacement + data[offset + len(replacement):]

    yield "two-soi", data[:2] + data
    yield "two-sof", data[:frame_end] + data[frame:frame_end] + data[frame_end:]
    yield "no-sof", data[:frame] + data[frame_end:]
    yield "no-sos", data[:scan] + b"\xff\xd9"
    yield "no-image", b"\xff\xd8\xff\xd9"
    yield "unexpected-additional-scan", data[:-2] + data[scan:]
    yield "unsupported-sof", change(frame + 1, b"\xc5")
    yield "empty-image", change(frame + 5, b"\x00\x00")
    yield "oversized-image", change(frame + 5, b"\xff\xff")
    yield "invalid-frame-length", change(frame + 3, b"\x0e")
    yield "unsupported-precision", change(frame + 4, b"\x09")
    yield "invalid-sampling-factors", change(frame + 11, b"\x20")
    yield "oversized-mcu", change(frame + 11, b"\x44")
    yield "missing-quantization", change(frame + 12, b"\x03")
    yield "bad-quantization-index", change(quant + 4, b"\x04")
    yield "bad-huffman-index", change(huffman + 4, b"\x04")
    yield "bad-restart-length", change(restart + 3, b"\x03")
    yield "bad-scan-length", change(scan + 4, b"\x00")
    yield "unknown-scan-id", change(scan + 5, b"\x44")
    yield "duplicate-scan-id", change(scan + 7, data[scan + 5:scan + 6])
    yield "missing-huffman", change(scan + 6, b"\x30")
    yield "missing-ac-huffman", change(scan + 6, b"\x03")
    yield "out-of-range-ac-huffman", change(scan + 6, b"\x0f")
    yield "nonsequential-parameters", change(scan + 4 + data[scan + 4] * 2 + 2, b"\x3e")
    yield "unknown-jfif-version", change(data.index(b"JFIF\x00") + 5, b"\x03\x04")
    yield "unknown-marker", data[:2] + bytes.fromhex("fff0") + data[2:]
    yield "bad-arithmetic-index", data[:2] + bytes.fromhex("ffcc00042000") + data[2:]
    yield "bad-arithmetic-value", data[:2] + bytes.fromhex("ffcc0004000f") + data[2:]
    entries = bytes(value for index in range(11) for value in (index, 0x11, 0))
    yield ("too-many-components", data[:frame + 2] + bytes.fromhex("0029")
           + data[frame + 4:frame + 9] + bytes([11]) + entries + data[frame_end:])
    rgb = fixture("diagnostics-rgb", width=41, height=33, jpeg_color=2).read_bytes()
    transform = rgb.index(b"Adobe") + 11
    yield "unknown-adobe-transform", rgb[:transform] + b"\x03" + rgb[transform + 1:]
    lossless = fixture("diagnostics-lossless", width=41, height=33, sampling=11,
                       predictor=4, restart=41).read_bytes()
    dri = lossless.index(b"\xff\xdd")
    yield "bad-lossless-restart", lossless[:dri + 4] + bytes.fromhex("0005") + lossless[dri + 6:]
    sos = lossless.index(b"\xff\xda")
    predictor = sos + 5 + lossless[sos + 4] * 2
    yield "bad-lossless-predictor", lossless[:predictor] + b"\x08" + lossless[predictor + 1:]
    progressive = fixture("diagnostics-progressive", width=41, height=33, progressive=1).read_bytes()
    sos = progressive.index(b"\xff\xda")
    params = sos + 5 + progressive[sos + 4] * 2
    yield "bad-progression", progressive[:params] + b"\x40" + progressive[params + 1:]


def classify(result):
    diagnostic = result.stderr.decode(errors="replace").strip().splitlines()
    if result.returncode != 0:
        if result.returncode != 1 or any("panicked" in line for line in diagnostic):
            raise RuntimeError(f"unexpected process failure: {result.returncode}, {diagnostic}")
        return "fatal", diagnostic
    if diagnostic:
        return "warning", diagnostic
    return "clean", diagnostic


def oracle_diagnostic(line):
    _, _, message = line.split(" ", 2)
    names = {
        "Empty input file": "EmptyInput",
        "Premature end of JPEG file": "PrematureEndOfFile",
        "Corrupt JPEG data: premature end of data segment": "PrematureEntropyMarker",
        "Corrupt JPEG data: bad Huffman code": "InvalidHuffmanCode",
        "Corrupt JPEG data: bad arithmetic code": "InvalidArithmeticCode",
        "Bogus Huffman table definition": "InvalidHuffmanTable",
        "Invalid JPEG file structure: two SOI markers": "DuplicateSoi",
        "Invalid JPEG file structure: two SOF markers": "DuplicateSof",
        "Invalid JPEG file structure: SOS before SOF": "MissingSof",
        "Invalid JPEG file structure: missing SOS marker": "MissingSos",
        "JPEG datastream contains no image": "NoImage",
        "Empty JPEG image (DNL not supported)": "EmptyImage",
        "Didn't expect more than one scan": "UnexpectedAdditionalScan",
        "Bogus marker length": "InvalidMarker",
        "Bogus sampling factors": "InvalidSamplingFactors",
        "Sampling factors too large for interleaved scan": "InterleavedMcuTooLarge",
        "Invalid SOS parameters for sequential JPEG": "NonSequentialScan",
    }
    if message in names:
        return (names[message],)
    if message.startswith("Not a JPEG file"):
        return ("MissingSoi",)
    patterns = {
        r"Unsupported marker type 0x([0-9a-f]+)": ("UnknownMarker", (16,)),
        r"Corrupt JPEG data: found marker 0x([0-9a-f]+) instead of RST(\d+)": ("RestartResync", (16, 10)),
        r"Corrupt JPEG data: (\d+) extraneous bytes before marker 0x([0-9a-f]+)": ("ExtraneousBytes", (10, 16)),
        r"Unsupported JPEG process: SOF type 0x([0-9a-f]+)": ("UnsupportedSof", (16,)),
        r"Maximum supported image dimension is (\d+) pixels": ("ImageTooBig", (10,)),
        r"Unsupported JPEG data precision (\d+)": ("UnsupportedDataPrecision", (10,)),
        r"Bogus DQT index (\d+)": ("InvalidQuantizationTableIndex", (10,)),
        r"Bogus DHT index (\d+)": ("InvalidHuffmanTableIndex", (10,)),
        r"Bogus DAC index (\d+)": ("InvalidArithmeticTableIndex", (10,)),
        r"Bogus DAC value 0x([0-9a-f]+)": ("InvalidArithmeticConditioning", (16,)),
        r"Invalid component ID (\d+) in SOS": ("InvalidComponentId", (10,)),
        r"Warning: unknown JFIF revision number (\d+)\.(\d+)": ("UnknownJfifRevision", (10, 10)),
        r"Too many color components: (\d+), max (\d+)": ("TooManyComponents", (10, 10)),
        r"Unknown Adobe color transform code (\d+)": ("UnknownAdobeTransform", (10,)),
        r"Invalid restart interval (\d+); must be an integer multiple of the number of MCUs in an MCU row \((\d+)\)":
            ("InvalidRestartInterval", (10, 10)),
        r"Invalid progressive/lossless parameters Ss=(\d+) Se=(\d+) Ah=(\d+) Al=(\d+)":
            ("InvalidScanProgression", (10, 10, 10, 10)),
    }
    table = re.fullmatch(r"(Quantization|Huffman) table 0x([0-9a-f]+) was not defined", message)
    if table is not None:
        return (f"Missing{table[1]}Table", int(table[2], 16))
    for pattern, (name, bases) in patterns.items():
        match = re.fullmatch(pattern, message)
        if match is not None:
            return (name, *(int(value, base) for value, base in zip(match.groups(), bases)))
    return (message,)


def rust_diagnostic(line):
    if line.startswith("warning "):
        message = line.split(" ", 2)[2].rsplit(" at byte ", 1)[0]
    else:
        message = line.split("kind: ", 1)[1].rsplit(", offset: ", 1)[0]
    return (message.split(" ", 1)[0], *(int(n) for n in re.findall(r": (\d+)", message)))


def main():
    counts = Counter()
    input_file = WORK / "damaged.jpg"
    reference = WORK / "damaged-oracle.pixels"
    decoded = WORK / "damaged-rust.pixels"
    failed = False
    for name, data in (*cases(), *marker_cases()):
        input_file.write_bytes(data)
        c = invoke(ORACLE, "pixels", input_file, reference, 0, 1, 1, 1, -1, check=False)
        rust = invoke(PIXELS, input_file, decoded, 1, -1, 1, 0, check=False)
        c_status, c_diag = classify(c)
        rust_status, rust_diag = classify(rust)
        counts[c_status, rust_status] += 1
        pixels_match = True
        if c_status == rust_status and c_status != "fatal":
            pixels_match = reference.read_bytes() == decoded.read_bytes()
            counts[f"{c_status}_pixel_match", pixels_match] += 1
        diagnostics_match = list(map(oracle_diagnostic, c_diag)) == list(map(rust_diagnostic, rust_diag))
        codes_match = [line.split()[1] for line in c_diag] == [line.split()[1] for line in rust_diag]
        counts["diagnostics_match", diagnostics_match] += 1
        counts["codes_match", codes_match] += 1
        if not diagnostics_match or not codes_match or c_status != rust_status or not pixels_match:
            failed = True
            print(f"{name}: DLL {c_status} {c_diag}; Rust {rust_status} {rust_diag}; {pixels_match=}")
    for result, count in sorted(counts.items()):
        print(f"{result}: {count}")
    if failed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
