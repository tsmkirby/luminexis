"""Generate DNG edge cases and compare full RawSpeed archive and Rust dumps."""

import argparse
import csv
import sys
import ctypes
from ctypes import wintypes
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import time
import zlib

ROOT = Path(__file__).resolve().parents[3]
PORT = ROOT / "ports" / "lx-rawspeed"
WORK = PORT / "target" / "p487"
ARCHIVE = PORT / "target" / "p485" / "archive_dump.exe"
RUST = PORT / "target" / "release" / "examples" / "compare_image.exe"
PACK = {1: "B", 2: "s", 3: "H", 4: "I", 5: "I", 7: "s", 10: "i"}


def pack(fmt, *values):
    return struct.pack(">" + fmt, *values)


def write_dng(path, *, bps, format_, cpp, size, blocks, tile=None, compression=1,
              predictor=None, opcodes=None, cfa=False, endian="<", extra=None):
    width, height = size
    fields = {
        254: (4, [0]), 256: (4, [width]), 257: (4, [height]),
        258: (3, [bps] * cpp), 259: (3, [compression]),
        262: (3, [32803 if cfa else 34892]), 271: (2, b"Fixture\0"),
        272: (2, b"Synthetic\0"), 277: (3, [cpp]), 284: (3, [1]),
        339: (3, [format_] * cpp), 50706: (1, [1, 4, 0, 0]),
    }
    if tile:
        fields[322] = (4, [tile[0]])
        fields[323] = (4, [tile[1]])
        offsets_tag, counts_tag = 324, 325
    else:
        fields[278] = (4, [height])
        offsets_tag, counts_tag = 273, 279
    if cfa:
        fields[33421] = (3, [2, 2])
        fields[33422] = (1, [0, 1, 1, 2])
    if predictor is not None:
        fields[317] = (3, [predictor])
    if opcodes is not None:
        fields[51008] = (7, opcodes)
    fields[offsets_tag] = (4, [0] * len(blocks))
    fields[counts_tag] = (4, list(map(len, blocks)))
    fields.update(extra or {})
    ifd = bytearray(struct.pack(endian + "H", len(fields)))
    tail = bytearray()
    base = 8 + 2 + 12 * len(fields) + 4
    offsets_slot = None
    for tag, (kind, values) in sorted(fields.items()):
        count = len(values) // 2 if kind in (5, 10) else len(values)
        data = values if kind in (2, 7) else struct.pack(endian + PACK[kind] * len(values), *values)
        ifd += struct.pack(endian + "HHI", tag, kind, count)
        if len(data) <= 4:
            if tag == offsets_tag:
                offsets_slot = (ifd, len(ifd))
            ifd += data.ljust(4, b"\0")
        else:
            if tag == offsets_tag:
                offsets_slot = (tail, len(tail))
            ifd += struct.pack(endian + "I", base + len(tail))
            tail += data
    offset = base + len(tail)
    output, slot = offsets_slot
    for block in blocks:
        struct.pack_into(endian + "I", output, slot, offset)
        slot += 4
        offset += len(block)
    header = (b"II" if endian == "<" else b"MM") + struct.pack(endian + "HI", 42, 8)
    path.write_bytes(header + ifd + bytes(4) + tail + b"".join(blocks))


def opcode(code, payload, flags=0):
    return pack("IIII", code, 0x01030000, flags, len(payload)) + payload


def deflate_block(width, height, cpp, bps, factor):
    stride = width * cpp
    bytes_per_sample = bps // 8
    row = bytearray(stride * bytes_per_sample)
    data = bytearray()
    for y in range(height):
        for x in range(stride):
            if bps == 16:
                sample = [0x0001, 0x8002, 0x3c00, 0x7c00, 0x7e00, 0xbc20]
            elif bps == 24:
                sample = [0x000001, 0x800002, 0x3f0000, 0x7f0000, 0x7fa000, 0xbf2000]
            else:
                sample = [0x00000001, 0x80000002, 0x3f800000, 0x7f800000, 0x7fc00001, 0xbf820000]
            for plane, byte in enumerate(sample[(x + y) % len(sample)].to_bytes(bytes_per_sample, "big")):
                row[plane * stride + x] = byte
        data += row[:factor * cpp]
        data += bytes((row[i] - row[i - factor * cpp]) % 256 for i in range(factor * cpp, len(row)))
    return zlib.compress(data)


def fixtures():
    for bps in (16, 24, 32):
        for predictor, factor in [(3, 1), (34894, 2), (34895, 4)]:
            path = WORK / f"float-{bps}-{predictor}.dng"
            width, height, cpp = 7, 3, 3
            block = deflate_block(width, height, cpp, bps, factor)
            write_dng(path, bps=bps, format_=3, cpp=cpp, size=(11, 5),
                      blocks=[block] * 4, tile=(width, height), compression=8, predictor=predictor)
            yield path
        for endian in ("<", ">"):
            path = WORK / f"float-{bps}-{'le' if endian == '<' else 'be'}.dng"
            block = b"".join(i.to_bytes(bps // 8, "little" if endian == "<" else "big")
                             for i in range(72))
            write_dng(path, bps=bps, format_=3, cpp=3, size=(8, 3), blocks=[block], endian=endian)
            yield path

    for endian in ("<", ">"):
        for bps in range(1, 17):
            path = WORK / f"int-{bps}-{'le' if endian == '<' else 'be'}.dng"
            values = [i % (1 << bps) for i in range(32)]
            if bps == 16:
                block = struct.pack(endian + "H" * len(values), *values)
            elif bps == 8:
                block = bytes(values)
            else:
                bits = "".join(f"{i:0{bps}b}" for i in values)
                block = int(bits, 2).to_bytes(len(bits) // 8, "big")
            write_dng(path, bps=bps, format_=1, cpp=1, size=(8, 4), blocks=[block], endian=endian)
            yield path

    region = pack("8I", 0, 0, 3, 6, 0, 1, 1, 2)
    operations = [
        opcode(4, pack("2I", 65535, 0)),
        opcode(5, pack("9I", 0, 1, 1, 0, 0, 3, 5, 4, 6)),
        opcode(6, pack("4I", 1, 1, 4, 7)),
        opcode(7, region + pack("I4H", 4, 113, 205, 412, 1199)),
        opcode(8, region + pack("I4d", 3, 0.013, 2.124, -1.71, 0.66)),
        opcode(10, region + pack("I3f", 3, 0.031, -0.013, 0.1)),
        opcode(11, region + pack("I3f", 3, 0.01, 0, 0.2)),
        opcode(12, region + pack("I3f", 3, 0.742, 2.093, 0.110)),
        opcode(13, region + pack("I3f", 3, 2.213, 1.001, 0.934)),
    ]
    for name, ops, cfa in (
        ("opcodes", operations, True),
        ("opcodes-optional-empty", [opcode(9, b"", 1)], False),
        ("opcodes-optional-payload", [opcode(9, b"\0", 1)], False),
        ("opcodes-required", [opcode(9, b"")], False),
        ("opcodes-unknown", [opcode(99, b"", 1)], False),
        ("opcodes-empty-trim", [opcode(6, pack("4I", 0, 0, 0, 8))], False),
        ("opcodes-truncated", [opcode(8, b"\0")[:-1]], False),
    ):
        path = WORK / (name + ".dng")
        samples = [i % 4 for i in range(32)]
        samples[18] = 65535
        write_dng(path, bps=16, format_=1, cpp=1, size=(8, 4),
                  blocks=[struct.pack("<32H", *samples)], cfa=cfa,
                  opcodes=pack("I", len(ops)) + b"".join(ops))
        yield path

    def jpeg_marker(code, payload):
        return bytes((255, code)) + pack("H", len(payload) + 2) + payload

    for precision, version, components, frame in [
        (12, 4, 2, (4, 4)), (12, 4, 4, (4, 2)),
        (16, 0, 1, (8, 4)), (16, 4, 1, (8, 4)),
    ]:
        width, height = frame
        diff = 16 if precision == 16 else 0
        jpeg = b"\xff\xd8"
        jpeg += jpeg_marker(0xc4, bytes([0, 1] + [0] * 15 + [diff]))
        jpeg += jpeg_marker(0xc3, pack("BHHB", precision, height, width, components) +
                            bytes(v for c in range(1, components + 1) for v in (c, 0x11, 0)))
        jpeg += jpeg_marker(0xda, bytes([components] +
                            [v for c in range(1, components + 1) for v in (c, 0)] + [1, 0, 0]))
        bits = "01" + "0" * 15 if version == 0 else "0"
        bits *= width * height * components
        bits += "0" * (-len(bits) % 8)
        jpeg += int(bits, 2).to_bytes(len(bits) // 8, "big") + b"\xff\xd9" + bytes(8)
        path = WORK / f"ljpeg-{precision}-{version}-{components}.dng"
        write_dng(path, bps=precision, format_=1, cpp=1, size=(13, 7), tile=(8, 4),
                  blocks=[jpeg] * 4, compression=7, cfa=True, extra={50706: (1, [1, version, 0, 0])})
        yield path

    region_float = pack("8I", 0, 1, 4, 8, 1, 2, 2, 3)
    operations_float = [
        opcode(10, region_float + pack("I2f", 2, 0.0625, -0.25)),
        opcode(13, region_float + pack("I3f", 3, 1.5, 0.5, 2.3)),
    ]
    path = WORK / "opcodes-float-planes.dng"
    write_dng(path, bps=32, format_=3, cpp=3, size=(8, 4),
              blocks=[struct.pack("<96f", *(i / 100 for i in range(96)))],
              opcodes=pack("I", len(operations_float)) + b"".join(operations_float))
    yield path

    for name, size, pattern, prescale in [
        ("vc5-rggb", (48, 48), [0, 1, 1, 2], 0),
        ("vc5-gbrg", (50, 54), [1, 2, 0, 1], 0x2a00),
    ]:
        width, height = size
        stream = bytearray(b"VC-5")
        for tag, value in [(0x0c, 4), (0x0e, 10), (0x14, width), (0x15, height),
                           (0x54, 4), (0x66, 12), (0x6a, 2), (0x6b, 2), (0x6c, 1)]:
            stream += pack("HH", tag, value)
        for channel in range(4):
            stream += pack("4H", 0x3e, channel, 0x6d, prescale)
            for band in range(10):
                dim = (16, 16, 16, 16, 8, 8, 8, 4, 4, 4)[band]
                area = ((width + dim - 1) // dim) * ((height + dim - 1) // dim)
                stream += pack("2H", 0x30, band)
                if band == 0:
                    stream += pack("2H", 0x23, 16)
                    bits = "".join(f"{(14700 + channel * 134 + i * 15):016b}" for i in range(area))
                    alignment = 64
                else:
                    stream += pack("2H", 0x35, 3)
                    bits = ("100" if band % 2 == 0 else "101") + "0" * (area - 1)
                    bits += f"{0x03114ba3:026b}0"
                    alignment = 32
                bits += "0" * (-len(bits) % alignment)
                block = int(bits, 2).to_bytes(len(bits) // 8, "big")
                stream += pack("2H", 0x6000, len(block) // 4) + block
        path = WORK / (name + ".dng")
        write_dng(path, bps=12, format_=1, cpp=1, size=size, blocks=[stream],
                  cfa=True, compression=9, extra={33422: (1, pattern)})
        yield path

    for name, extra in [
        ("linearization", {50712: (3, [7, 15, 16, 21, 65, 122])}),
        ("black-deltas", {50713: (3, [2, 2]), 50714: (5, [4, 1, 11, 2, 61, 1, 77, 2]),
                          50715: (10, [2, 1, -6, 1] * 4), 50716: (10, [-10, 1, 20, 1] * 2)}),
        ("mask-and-crop", {50829: (4, [1, 1, 4, 8]), 50719: (4, [1, 1]),
                           50720: (4, [5, 2]), 50830: (4, [0, 0, 1, 8, 1, 0, 4, 1])}),
        ("white-xy", {50778: (3, [21]), 50721: (10, [270, 256, 10, 256, -10, 256,
                        34, 256, 247, 256, -6, 256, 15, 256, -24, 256, 333, 256]),
                        50729: (5, [19, 64, 21, 64])}),
    ]:
        path = WORK / (name + ".dng")
        samples = struct.pack("<32H", *(i % 7 for i in range(32)))
        write_dng(path, bps=16, format_=1, cpp=1, size=(8, 4), blocks=[samples], cfa=True, extra=extra)
        yield path
    path = WORK / "no-identity.dng"
    write_dng(path, bps=16, format_=1, cpp=1, size=(8, 4), blocks=[bytes(64)],
              extra={271: (7, b""), 272: (7, b""), 50708: (2, b"Shared fixture\0")})
    data = bytearray(path.read_bytes())
    # Replace MAKE and MODEL IDs with private tags so both are absent.
    for i in range(struct.unpack_from("<H", data, 8)[0]):
        offset = 10 + i * 12
        tag, = struct.unpack_from("<H", data, offset)
        if tag in (271, 272):
            struct.pack_into("<H", data, offset, tag + 62000)
    path.write_bytes(data)
    yield path

    for name, op in [
        ("opcodes-float-constant", opcode(4, pack("2I", 0, 0))),
        ("opcodes-float-map", opcode(7, region_float + pack("IH", 1, 0))),
    ]:
        path = WORK / (name + ".dng")
        write_dng(path, bps=32, format_=3, cpp=3, size=(8, 4), blocks=[bytes(384)],
                  opcodes=pack("I", 1) + op)
        yield path

    for name, extra in [
        ("unsupported-dng-version", {50706: (1, [2, 0, 0, 0])}),
        ("unsupported-sample-format", {339: (3, [2])}),
        ("unsupported-bps", {258: (3, [17])}),
        ("empty-strip", {279: (4, [0])}),
        ("bad-strip-count", {278: (4, [2])}),
    ]:
        path = WORK / (name + ".dng")
        write_dng(path, bps=16, format_=1, cpp=1, size=(8, 4), blocks=[bytes(64)], extra=extra)
        yield path

    path = WORK / "opcodes-stage2-and-3-unused.dng"
    bad_list = pack("I", 1) + opcode(99, b"")
    write_dng(path, bps=16, format_=1, cpp=1, size=(8, 4), blocks=[bytes(64)],
              extra={51009: (7, bad_list), 51022: (7, bad_list)})
    yield path

    for name, predictor, block in [
        ("deflate-predictor", 2, b"xx"),
        ("deflate-corrupt", 3, b"xx"),
    ]:
        path = WORK / (name + ".dng")
        write_dng(path, bps=16, format_=3, cpp=1, size=(8, 4),
                  blocks=[block], compression=8, predictor=predictor)
        yield path


def checksum(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def timed(command, env):
    if os.name != "nt":
        raise RuntimeError("This driver uses Windows GetProcessTimes")
    get_times = ctypes.windll.kernel32.GetProcessTimes
    get_times.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
    start = time.perf_counter()
    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
        try:
            _, stderr = proc.communicate(timeout=600)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.communicate()
            raise RuntimeError(f"Killed command after ten minutes: {command[0]}") from None
        times = [wintypes.FILETIME() for _ in range(4)]
        if not get_times(int(proc._handle), *(ctypes.byref(t) for t in times)):
            raise ctypes.WinError()
        cpu = sum((t.dwHighDateTime << 32) | t.dwLowDateTime for t in times[2:]) / 10000
        return proc.returncode, stderr.decode(errors="replace").strip(), cpu, (time.perf_counter() - start) * 1000


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("which", choices=("corpus", "synthetic", "all"))
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    corpus = sorted((ROOT / "bench/work/rawcorpus").glob("*.[dD][nN][gG]"))
    corpus += [ROOT / "bench/work/corpus/leica.dng"]
    files = []
    if args.which != "synthetic":
        files += corpus
    if args.which != "corpus":
        files += list(fixtures())
    env = os.environ.copy()
    env["PATH"] = os.pathsep.join((str(ROOT / "luminexis/runtime/darktable/bin"), env["PATH"]))
    failed = False
    csv_out = csv.writer(sys.stdout, lineterminator="\n")
    csv_out.writerow(["input", "workers", "archive_cpu_ms", "rust_cpu_ms",
                      "archive_wall_ms", "rust_wall_ms", "result"])
    for i, path in enumerate(files):
        source_hash = checksum(path)
        dumps = []
        for workers in (1, 8):
            env["OMP_NUM_THREADS"] = str(workers)
            archive = WORK / f"{args.which}-gate-{i}-{workers}.archive"
            rust = WORK / f"{args.which}-gate-{i}-{workers}.rust"
            a, aerr, acpu, awall = timed([ARCHIVE, PORT / "data/cameras.xml", path, archive], env)
            if a:
                raise RuntimeError(f"archive driver failed for {path.name}: {aerr}")
            r, rerr, rcpu, rwall = timed([RUST, "--dump", path, rust], env)
            if r:
                raise RuntimeError(f"Rust driver failed for {path.name}: {rerr}")
            r, rerr, _, _ = timed([RUST, "--compare", archive, rust], env)
            dumps.append((checksum(archive), checksum(rust)))
            failed |= bool(r)
            csv_out.writerow([path.name, workers, f"{acpu:.2f}", f"{rcpu:.2f}",
                              f"{awall:.2f}", f"{rwall:.2f}", rerr if r else "pass"])
            sys.stdout.flush()
        if dumps[0] != dumps[1]:
            failed = True
            print(f"worker mismatch: {path.name}", flush=True)
        if source_hash != checksum(path):
            raise RuntimeError(f"input changed: {path}")
    return failed


if __name__ == "__main__":
    raise SystemExit(main())
