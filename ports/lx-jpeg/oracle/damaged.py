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
    }
    if message in names:
        return (names[message],)
    if message.startswith("Not a JPEG file"):
        return ("MissingSoi",)
    patterns = {
        r"Unsupported marker type 0x([0-9a-f]+)": ("UnknownMarker", (16,)),
        r"Corrupt JPEG data: found marker 0x([0-9a-f]+) instead of RST(\d+)": ("RestartResync", (16, 10)),
        r"Corrupt JPEG data: (\d+) extraneous bytes before marker 0x([0-9a-f]+)": ("ExtraneousBytes", (10, 16)),
    }
    for pattern, (name, bases) in patterns.items():
        match = re.fullmatch(pattern, message)
        if match is not None:
            return (name, *(int(value, base) for value, base in zip(match.groups(), bases)))
    return (message,)


def rust_diagnostic(line):
    if line.startswith("warning "):
        message = line.removeprefix("warning ").rsplit(" at byte ", 1)[0]
    else:
        message = line.split("kind: ", 1)[1].rsplit(", offset: ", 1)[0]
    return (message.split(" ", 1)[0], *(int(n) for n in re.findall(r": (\d+)", message)))


def main():
    counts = Counter()
    input_file = WORK / "damaged.jpg"
    reference = WORK / "damaged-oracle.pixels"
    decoded = WORK / "damaged-rust.pixels"
    for name, data in cases():
        input_file.write_bytes(data)
        c = invoke(ORACLE, "pixels", input_file, reference, 0, 1, 1, 1, -1, check=False)
        rust = invoke(PIXELS, input_file, decoded, 1, -1, 1, 0, check=False)
        c_status, c_diag = classify(c)
        rust_status, rust_diag = classify(rust)
        counts[c_status, rust_status] += 1
        if c_status == rust_status and c_status != "fatal":
            counts[f"{c_status}_pixel_match", reference.read_bytes() == decoded.read_bytes()] += 1
        diagnostics_match = list(map(oracle_diagnostic, c_diag)) == list(map(rust_diagnostic, rust_diag))
        counts["diagnostics_match", diagnostics_match] += 1
        if not diagnostics_match or c_status != rust_status:
            print(f"{name}: DLL {c_status} {c_diag}; Rust {rust_status} {rust_diag}")
    for result, count in sorted(counts.items()):
        print(f"{result}: {count}")


if __name__ == "__main__":
    main()
