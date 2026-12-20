"""Compare Sony and MRW corpus files and synthetic fixtures with the archive."""
# SPDX-License-Identifier: LGPL-2.1-or-later

import argparse
import json
import os
from pathlib import Path
from struct import pack, unpack_from
import subprocess
from tempfile import TemporaryDirectory
from threading import Timer

from compare_corpus import check, equal_streams, header, run, sha256


CORPUS_REJECTIONS = {
    "Hasselblad Lunar": "dispatch",
    "Sony ILCE-7M5": "decode_raw",
    "Sony ILME-FX2": "decode_raw",
}


def tag(number, kind, *values):
    formats = {1: "B", 3: "H", 4: "I", 7: "B"}
    return number, kind, len(values), pack("<" + formats[kind] * len(values), *values)


def string_tag(number, value):
    return number, 2, len(value) + 1, value + b"\0"


def sony_tiff(model, tags, payloads, second_make=False):
    result = bytearray(512)
    result[:8] = b"II" + pack("<HI", 42, 8)
    tags = sorted([string_tag(271, b"SONY"), string_tag(272, model), *tags])
    end = 10 + 12 * len(tags)
    result[8:10] = pack("<H", len(tags))
    data_offset = 300
    for index, (number, kind, count, data) in enumerate(tags):
        at = 10 + index * 12
        result[at:at + 8] = pack("<HHI", number, kind, count)
        if len(data) > 4:
            result[at + 8:at + 12] = pack("<I", data_offset)
            result[data_offset:data_offset + len(data)] = data
            data_offset += len(data)
        else:
            result[at + 8:at + 12] = data.ljust(4, b"\0")
    if second_make:
        result[end:end + 4] = pack("<I", 240)
        result[240:258] = pack("<HHHI", 1, 271, 2, 5) + pack("<II", 290, 0)
        result[290:295] = b"SONY\0"
    check(end < 240 and data_offset <= 512, "synthetic TIFF directory overflow")
    for offset, payload in payloads:
        result.extend(bytes(max(0, offset + len(payload) - len(result))))
        result[offset:offset + len(payload)] = payload
    return result


def bits_msb(bits):
    bits += "0" * (-len(bits) % 8)
    return bytes(int(bits[i:i + 8], 2) for i in range(0, len(bits), 8))


def arw1(samples):
    # Predictor starts at 0, then +6 and -4. Remaining differences are zero.
    # The length-3 prefix is 010, followed by the three difference bits.
    blocks, tail = divmod(samples - 6, 8)
    return bits_msb("010110010011" + "011" * 4) + b"\x6d\xb6\xdb" * blocks + bits_msb("011" * tail)


def arw2():
    def block(high, low, imax, imin):
        value = high | low << 11 | imax << 22 | imin << 26
        for index in range(14):
            value |= (index * 9 & 127) << (30 + index * 7)
        return value.to_bytes(16, "little")

    return b"".join(block(900 + row, 100 + row, 0, 1) +
                    block(1500 + row, 200 + row, 15, 14) for row in range(8))


def ljpeg(precision):
    # One one-bit Huffman symbol, difference zero, for a 4 x 2 tile.
    return (bytes.fromhex("ffd8 ffc4 0014 00 01") + bytes(15) + b"\0" +
            bytes.fromhex("ffc3 000b") + bytes([precision]) +
            bytes.fromhex("0002 0004 01 01 11 00 ffda 0008 01 01 00 01 00 00 00 ffd9") +
            bytes(8))


def fixtures():
    model = b"DSLR-A200"

    def compressed(width, height, depth, payload, *, strip_count=1, curve=True, **options):
        tags = [
            tag(256, 4, width), tag(257, 4, height), tag(258, 3, depth),
            tag(259, 3, 32767), tag(273, 4, *([512] * strip_count)), tag(279, 4, len(payload)),
        ]
        if curve:
            tags.append(tag(0x7010, 3, 256, 512, 1024, 2048))
        return sony_tiff(model, tags, [(512, payload)], **options)

    yield "arw1.ARW", compressed(4, 2, 12, arw1(40)), (2, 2, 2, 6)
    yield "arw2-8.ARW", compressed(32, 8, 8, arw2()), (23359,)
    yield "arw2-8-secondary-make.ARW", compressed(32, 8, 14, arw2(), second_make=True), (23359,)
    packed = (0x123 | 0x456 << 12).to_bytes(3, "little") * 4
    yield "arw2-12.ARW", compressed(4, 2, 12, packed), (0x123, 0x456)
    yield "arw2-14-unsupported.ARW", compressed(4, 2, 14, bytes(14)), "decode_raw"
    yield "arw2-missing-curve.ARW", compressed(32, 8, 8, arw2(), curve=False), "decode_raw"
    yield "arw2-multiple-strips.ARW", compressed(32, 8, 8, arw2(), strip_count=2), "decode_raw"
    broken = bytearray(arw2())
    broken[:4] = (int.from_bytes(broken[:4], "little") & ~(15 << 26)).to_bytes(4, "little")
    yield "arw2-conflicting-extrema.ARW", compressed(32, 8, 8, broken), "decode_raw"

    for precision in (8, 12, 14):
        jpeg = ljpeg(precision)
        offsets = tuple(600 + index * len(jpeg) for index in range(4))
        tags = [
            tag(256, 4, 8), tag(257, 4, 4), tag(258, 3, precision), tag(259, 3, 7),
            tag(262, 3, 32803), tag(273, 4, 0), tag(322, 4, 4), tag(323, 4, 2),
            tag(324, 4, *offsets), tag(325, 4, *([len(jpeg)] * 4)), tag(0x7038, 3, 6, 2),
        ]
        payloads = [(offset, jpeg) for offset in offsets]
        yield f"ljpeg-{precision}.ARW", sony_tiff(model, tags, payloads), (1 << (precision - 1),) * 8
        if precision == 12:
            overlap = [entry if entry[0] != 324 else tag(324, 4, offsets[0], *offsets[:3])
                       for entry in tags]
            yield "ljpeg-overlap.ARW", sony_tiff(model, overlap, payloads), "decode_raw"
            partial = [entry if entry[0] != 256 else tag(256, 4, 6) for entry in tags]
            yield "ljpeg-partial-edge.ARW", sony_tiff(model, partial, payloads), "decode_raw"

    wb = b"\0WBG" + pack("<I", 12) + bytes(4) + pack("<4H", 301, 401, 601, 701)
    private = b"\0MRI" + pack("<I", len(wb)) + wb
    tags = [tag(330, 4, 1024), tag(0xC634, 4, 512)]
    payloads = [(512, private), (1024, arw1(3881 * 2608))]
    yield "transitional-A100.ARW", sony_tiff(b"DSLR-A100", tags, payloads), (2,) * 8

    samples = (0x123, 0x456, 0x789, 0xAB, 0xABC, 0xDEF, 0x111, 0x222)
    # Fixed public-format test vectors with invented keys and image samples.
    srf_head = bytes.fromhex(
        "64e2c15edb1b05c382cb9bcefd90d7f5cc52b5204d17fd83a7255ddd610ee732a2c1d1fa583286bc")
    srf_pixels = bytes.fromhex("918169c7fc9ecbe9a9a1cfd0b6a1ba1a")
    tags = [tag(256, 4, 80), tag(257, 4, 2)]
    payloads = [(164600, srf_head), (200896, b"\x01\0\0\0\x52\x34\x78\xcf"),
                (862144, srf_pixels.ljust(80 * 2 * 2, b"\0"))]
    yield "encrypted.SRF", sony_tiff(b"DSC-F828", tags, payloads), samples

    strip = pack(">8H", *samples) * 16
    maker_note = bytes.fromhex(
        "3e0c935d30ded71ba00da0799f119bd839021c8f599e8571341f56b58e1e74941c"
        "3adbbca90189ea504a9690653e69fdc1e35529ea7ccb2dbb56d677")
    maker_index = pack("<H", 3) + pack("<HHII", 0x7200, 4, 1, 4096)
    maker_index += pack("<HHII", 0x7201, 4, 1, len(maker_note))
    maker_index += pack("<HHI", 0x7221, 7, 4) + pack("<II", 0x54B6F18E, 0)
    tags = [tag(256, 4, 64), tag(257, 4, 2), tag(259, 3, 1), tag(273, 4, 512),
            tag(279, 4, len(strip)), tag(0xC634, 4, 2048)]
    payloads = [(512, strip), (2048, maker_index), (4096, maker_note)]
    yield "encrypted-maker-note.SR2", sony_tiff(b"DSC-R1", tags, payloads), samples


def verify_case(raw, expected, work, archive, rust, cameras):
    first = {}
    for count in (1, 8):
        env = dict(os.environ, OMP_NUM_THREADS=str(count))
        cpp_dump = work / f"archive-{count}.lxrs"
        rust_dump = work / f"rust-{count}.lxrs"
        run([archive, cameras, raw, cpp_dump], env, cameras.parent)
        run([rust, raw, cpp_dump, rust_dump], env, cameras.parent)
        for path in (cpp_dump, rust_dump):
            with path.open("rb") as stream:
                fields = header(stream, b"LXRAWSPEED 1")
                if isinstance(expected, str):
                    check(fields["status"] == "error" and fields["stage"] == expected
                          and fields["kind"] == "RawDecoder", f"{raw.name}: wrong rejection")
                else:
                    check(fields["status"] == "ok", f"{raw.name}: fixture did not decode: {fields}")
                    pixels = stream.read(2 * len(expected))
                    check(unpack_from("<" + "H" * len(expected), pixels) == expected,
                          f"{raw.name}: unexpected synthetic pixels")
                    if raw.name in {"transitional-A100.ARW", "encrypted-maker-note.SR2"}:
                        wb = unpack_from("<4I", pack("<4f", 301, 401, 701, 0))
                        check(fields["white_balance_bits"] == ",".join(map(str, wb)) + ",",
                              f"{raw.name}: unexpected white balance")
                    if raw.suffix == ".SR2":
                        check(fields["white_point"] == "14777" and
                              fields["black_level_separate"] == "2,2:40,41,42,43,",
                              f"{raw.name}: unexpected maker-note levels")
                    if raw.name.startswith(("ljpeg-8", "ljpeg-12", "ljpeg-14")):
                        check(fields["dimensions"] == "6,2", f"{raw.name}: unexpected JPEG crop")
                if count == 1:
                    first[path.name.split("-")[0]] = sha256(path)
                else:
                    check(first[path.name.split("-")[0]] == sha256(path),
                          f"{raw.name}: {path.name} changed with worker count")
        if fields["status"] == "ok":
            with cpp_dump.open("rb") as cpp, rust_dump.open("rb") as rs:
                check(equal_streams(cpp, rs), f"{raw.name}: dump bytes differ")
    print(f"{raw.name} {fields['status']} 1/8", flush=True)


def benchmark(raw, cameras, output, rust, workers, rejected):
    import ctypes
    from ctypes import wintypes

    get_times = ctypes.WinDLL("kernel32", use_last_error=True).GetProcessTimes
    get_times.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
    get_times.restype = wintypes.BOOL

    def cpu_ticks(process):
        times = [wintypes.FILETIME() for _ in range(4)]
        if not get_times(int(process._handle), *(ctypes.byref(time) for time in times)):
            raise ctypes.WinError(ctypes.get_last_error())
        return sum((time.dwHighDateTime << 32) | time.dwLowDateTime for time in times[2:])

    env = dict(os.environ, OMP_NUM_THREADS=str(workers))
    iterations = 2000 if rejected else 15
    commands = [
        [output / "sony_timing.exe", cameras, raw, iterations],
        [rust.parent / "sony_timing.exe", raw, iterations],
    ]
    result = []
    for args in commands:
        with subprocess.Popen(list(map(str, args)), env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, text=True) as proc:
            watchdog = Timer(600, proc.kill)
            watchdog.start()
            try:
                ready = proc.stdout.readline().strip()
                check(ready == f"ready {int(rejected)}", f"{raw.name}: unexpected benchmark status")
                before = cpu_ticks(proc)
                elapsed, _ = proc.communicate("\n", timeout=600)
                check(proc.returncode == 0, f"{raw.name}: benchmark command failed")
                cpu_ms = (cpu_ticks(proc) - before) / (10_000 * iterations)
                elapsed_ms = int(elapsed) / (1_000_000 * iterations)
                result.extend([f"{cpu_ms:.3f}", f"{elapsed_ms:.3f}"])
            finally:
                watchdog.cancel()
                if proc.poll() is None:
                    proc.kill()
    print(f"{raw.name},{workers},{','.join(result)}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--synthetic-only", action="store_true")
    parser.add_argument("--benchmark", action="store_true", help="benchmark corpus inputs only")
    args = parser.parse_args()
    crate = Path(__file__).resolve().parents[1]
    root = crate.parents[1]
    output = crate / "target/p485"
    archive = output / "archive_dump.exe"
    rust = crate / "target/release/examples/compare_image.exe"
    cameras = crate / "data/cameras.xml"
    corpus = root / "bench/work/rawcorpus"
    manifest = json.loads((corpus / "manifest.json").read_text())
    check(len(manifest) == 10, "expected ten corpus files")
    if args.benchmark:
        print("fixture,workers,archive_cpu_ms,archive_elapsed_ms,rust_cpu_ms,rust_elapsed_ms",
              flush=True)
        for item in manifest:
            raw = corpus / item["file"]
            check(sha256(raw) == item["sha256"], f"{raw.name}: invalid input hash")
            rejected = item["camera"] in CORPUS_REJECTIONS
            for workers in (1, 8):
                benchmark(raw, cameras, output, rust, workers, rejected)
        return
    with TemporaryDirectory(prefix="sony-gate-", dir=output) as scratch:
        work = Path(scratch)
        if not args.synthetic_only:
            for item in manifest:
                raw = corpus / item["file"]
                check(sha256(raw) == item["sha256"], f"{raw.name}: invalid input hash")
                verify_case(raw, CORPUS_REJECTIONS.get(item["camera"], ()),
                            work, archive, rust, cameras)
                check(sha256(raw) == item["sha256"], f"{raw.name}: input changed")
        for name, data, expected in fixtures():
            raw = work / name
            raw.write_bytes(data)
            verify_case(raw, expected, work, archive, rust, cameras)


if __name__ == "__main__":
    main()
